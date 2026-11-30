pub(crate) mod timed_text;

use sha2::{Digest, Sha256};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::time::Duration;
use tokio::{io::AsyncReadExt, process::Command};

pub(crate) struct CommandOutput {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

/// The deadline includes both process exit and EOF on both output pipes.
/// Dropping a timed-out read closes our pipe ends even if a descendant inherited the writer.
pub(crate) async fn run_command(
    command: &mut Command,
    timeout: Duration,
) -> Result<CommandOutput, String> {
    let mut child = command
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .map_err(|error| format!("process_spawn_failed:{error}"))?;
    let mut stdout = child.stdout.take().ok_or("process_stdout_unavailable")?;
    let mut stderr = child.stderr.take().ok_or("process_stderr_unavailable")?;
    let outcome = tokio::time::timeout(timeout, async {
        let read_stdout = async {
            let mut bytes = Vec::new();
            stdout
                .read_to_end(&mut bytes)
                .await
                .map_err(|error| format!("process_stdout_read_failed:{error}"))?;
            Ok::<_, String>(bytes)
        };
        let read_stderr = async {
            let mut bytes = Vec::new();
            stderr
                .read_to_end(&mut bytes)
                .await
                .map_err(|error| format!("process_stderr_read_failed:{error}"))?;
            Ok::<_, String>(bytes)
        };
        let wait = async {
            child
                .wait()
                .await
                .map_err(|error| format!("process_wait_failed:{error}"))
        };
        let (status, stdout, stderr) = tokio::try_join!(wait, read_stdout, read_stderr)?;
        Ok(CommandOutput {
            status,
            stdout,
            stderr,
        })
    })
    .await;
    let result = outcome.unwrap_or_else(|_| Err("process_timeout".to_owned()));
    if result.is_err() {
        // Reap the direct child on timeout/read failure; kill_on_drop also covers cancellation.
        let _ = child.kill().await;
    }
    result
}

pub(crate) fn require_success(output: CommandOutput, prefix: &str) -> Result<(), String> {
    if output.status.success() {
        Ok(())
    } else {
        Err(format!(
            "{prefix}_failed:{}",
            String::from_utf8_lossy(&output.stderr).trim()
        ))
    }
}

pub(crate) fn prepare_output(storage_key: &str) -> Result<PathBuf, String> {
    let path = local_media_root().join(storage_key);
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)
            .map_err(|error| format!("output_directory_failed:{error}"))?;
    }
    Ok(path)
}

pub(crate) fn first_json_file(directory: &Path) -> Result<PathBuf, String> {
    std::fs::read_dir(directory)
        .map_err(|error| format!("output_directory_read_failed:{error}"))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| path.extension().and_then(|value| value.to_str()) == Some("json"))
        .ok_or_else(|| "asr_output_missing".to_owned())
}

pub(crate) fn local_media_root() -> PathBuf {
    std::env::var("LINGGAN_LOCAL_MEDIA_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(".linggan-local/media"))
}

pub(crate) fn ffmpeg_command() -> String {
    std::env::var("LINGGAN_FFMPEG_COMMAND")
        .unwrap_or_else(|_| "/opt/homebrew/bin/ffmpeg".to_owned())
}

pub(crate) fn whisper_command() -> String {
    std::env::var("LINGGAN_WHISPER_COMMAND")
        .unwrap_or_else(|_| "/Users/moglenny/Library/Python/3.9/bin/whisper".to_owned())
}

/// whisper 用哪个尺寸的模型。
///
/// `medium` 是 2026-09-16 实测选的，不是「越大越好」的直觉：在 M4 上跑一段 109.9 秒中文音频，
/// `medium` 用时 **187 秒（1.70 倍实时）**——这是**要上线的那个脚本**（带 `--initial_prompt`）
/// 的实测值，不加提示的裸跑是 181 秒，差的 6 秒不值得为它单独记一个数。
///
/// 代价是重跑 195 条视频（`derivatives/audio` 下实测合计 **6.35 小时**音频）需要约 **11 小时**：
/// 并发闸把 asr 限成同时 1 条，所以这就是墙钟时间。换来的是识别质量——`tiny` 此前一条都没跑成过，
/// 所以没有可比的历史质量数据，只能说 `tiny` 对中文严重不足。
///
/// **首次跑要注意：模型本体要现场下载（约 1.5GB），这段下载算在这条 asr 自己的 30 分钟预算里。**
/// `run_command` 是一到点就 `kill` 子进程的，慢网络下第一条可能整个被下载吃掉、被杀在中途。
/// 历史上唯一那一条非 `asr_output_missing` 的失败，正是 `tiny.pt` 校验和对不上、当场重下时被打断。
/// 所以**换模型后先单独把模型拉下来再开跑**，别让第一条去承担这 1.5GB。
pub(crate) fn whisper_model() -> String {
    std::env::var("LINGGAN_WHISPER_MODEL").unwrap_or_else(|_| "medium".to_owned())
}

/// 让 whisper 找得到 ffmpeg。
///
/// **这是 196 条视频转录里 195 条失败的根因。**whisper 自己不解析 `ffmpeg` 的绝对路径——它在
/// `audio.py` 里调裸 `ffmpeg`，交给 PATH。而本进程由 launchd 拉起，PATH 只有
/// `/Users/moglenny/.cargo/bin:/usr/bin:/bin:/usr/sbin:/sbin`，**没有 `/opt/homebrew/bin`**。
/// 后果比报错更难查：whisper 对每个音频片段打印一行 "Skipping …"，然后**以退出码 0 结束**，
/// 只是输出目录里空空如也。于是我们这边只看到 `asr_output_missing`（195 条），
/// 而它看起来像「视频里没人说话」，不像「工具链断了一节」。
///
/// **剩下那 1 条不是这个原因**，是 `tiny.pt` 校验和对不上、当场重下模型时被打断
/// （`last_error` 是 `asr_failed:` 加一段下载进度条）。它不改变结论——换成 `medium` 会重新
/// 拉一份模型，这条也会跟着重跑——但「196 条全部同一根因」是句假话，记清楚。
///
/// 补的是**我们已经知道的那个 ffmpeg 目录**，不是猜一个通用 PATH：`LINGGAN_FFMPEG_COMMAND`
/// 指向哪里，whisper 就看得见哪里。两处配置只有一个事实来源。
///
/// **拼接失败必须报错，不能就这么算了。** `join_paths` 在 Unix 上遇到带 `:` 的分量会返回
/// `Err`，此时若静默跳过，whisper 就回到 launchd 那个没有 `/opt/homebrew/bin` 的 PATH，
/// 于是「逐段 Skipping、退出码 0、输出目录空空如也、只看到 `asr_output_missing`」——
/// **和真修复之前一模一样，而且从外部完全区分不出来**。这个函数存在的全部理由就是不让人
/// 再经历一次那种排查，所以它自己的失败不能是同一种形态。
///
/// 两处提前返回不是失败：命令名里没有目录（裸 `ffmpeg`）时，子进程本来就要靠 PATH 找它，
/// 而 `command_available` 用的是同一条 PATH——那种情况下 asr 根本不会被启用。
pub(crate) fn apply_ffmpeg_path(command: &mut Command) -> Result<(), String> {
    let ffmpeg = ffmpeg_command();
    let Some(directory) = Path::new(&ffmpeg).parent() else {
        return Ok(());
    };
    if directory.as_os_str().is_empty() {
        return Ok(());
    }
    let inherited = std::env::var_os("PATH").unwrap_or_default();
    let entries = std::iter::once(directory.to_path_buf()).chain(std::env::split_paths(&inherited));
    let joined =
        std::env::join_paths(entries).map_err(|error| format!("ffmpeg_path_unusable:{error}"))?;
    command.env("PATH", joined);
    Ok(())
}

pub(crate) fn command_available(command: &str) -> bool {
    Path::new(command).is_file()
        || std::process::Command::new(command)
            .arg("--version")
            .output()
            .is_ok_and(|output| output.status.success())
}

pub(crate) fn ensure_local_input(path: &Path) -> Result<(), String> {
    let metadata = std::fs::metadata(path)
        .map_err(|error| format!("local_media_input_unavailable:{error}"))?;
    if !metadata.is_file() || metadata.len() == 0 {
        return Err("local_media_input_invalid".to_owned());
    }
    Ok(())
}

pub(crate) fn sha256_hex(value: &[u8]) -> String {
    Sha256::digest(value)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

/// 启动事件：与巡检 worker 同一张字段表、同一个 revision 来源（见 `runtime_event`）。
///
/// 两个 worker 的散文日志此前都不说「这句话是哪个部署说的」。加这一行之后，日志里的
/// `service` + `revision` 能把一次故障钉到某次部署上，而不用去比对启动时刻。
///
/// 只在拿到数据库地址之后说：没有地址是拒绝启动，那条路上不该先发出一行「我起来了」。
/// ffprobe（以 `-v error` 运行）的一次探测结果：`key` 这一项列出了至少一条记录吗
/// （`streams`、`packets` 等）。
///
/// 三种情况都算**探测失败**（由调用方走正常的失败重试），而不是读成「没有」——把探测失败说成
/// 「没有音轨／没有音频包」会把一次故障记成一个事实，并且不再重试：
/// - 退出码非零；
/// - `-v error` 下 stderr 不为空：损坏或截断的容器常常照样退出 0、给出空列表，同时在 stderr
///   报错，这时的空列表不是观察结论；
/// - 缺这一项或它不是列表。
pub(crate) fn probe_lists_entries(
    success: bool,
    stdout: &[u8],
    stderr: &[u8],
    key: &str,
) -> Result<bool, String> {
    if !success {
        return Err("media_probe_failed".to_owned());
    }
    let stderr = String::from_utf8_lossy(stderr);
    if !stderr.trim().is_empty() {
        let detail: String = stderr.trim().chars().take(300).collect();
        return Err(format!("media_probe_reported_errors:{detail}"));
    }
    let value: serde_json::Value =
        serde_json::from_slice(stdout).map_err(|_| "media_probe_invalid".to_owned())?;
    Ok(!value[key]
        .as_array()
        .ok_or_else(|| "media_probe_invalid".to_owned())?
        .is_empty())
}

pub(crate) fn emit_startup_event() {
    linggan_evidence::RuntimeEvent::new(
        linggan_evidence::SERVICE_MEDIA_WORKER,
        linggan_evidence::EVENT_STARTUP,
    )
    .emit();
}

#[cfg(test)]
mod probe_tests {
    use super::probe_lists_entries;

    fn clean(stdout: &[u8], key: &str) -> Result<bool, String> {
        probe_lists_entries(true, stdout, b"", key)
    }

    /// 2026-11-30 用本机 ffprobe 8.1 实测的三种输出形状：无音轨、声明了音轨却一个包都没有、正常音轨。
    #[test]
    fn probe_output_distinguishes_absent_empty_and_present_audio() {
        assert_eq!(
            clean(
                br#"{"programs":[],"stream_groups":[],"streams":[]}"#,
                "streams"
            ),
            Ok(false)
        );
        assert_eq!(
            clean(br#"{"programs":[],"streams":[{"index":1}]}"#, "streams"),
            Ok(true)
        );
        assert_eq!(clean(br#"{"packets":[]}"#, "packets"), Ok(false));
        assert_eq!(
            clean(br#"{"packets":[{"stream_index":1}]}"#, "packets"),
            Ok(true)
        );
    }

    /// 探测输出读不懂、退出码非零、或 stderr 报了错时，都是失败，不是「没有音轨」。
    #[test]
    fn an_unreliable_probe_is_a_failure_not_an_absence() {
        assert!(clean(b"", "packets").is_err());
        assert!(clean(br#"{"streams":[]}"#, "packets").is_err());
        assert!(clean(br#"{"packets":null}"#, "packets").is_err());
        assert!(probe_lists_entries(false, br#"{"packets":[]}"#, b"", "packets").is_err());
        let truncated = probe_lists_entries(
            true,
            br#"{"packets":[]}"#,
            b"[mov,mp4,m4a,3gp,3g2,mj2 @ 0x1] moov atom not found\n",
            "packets",
        );
        assert!(
            truncated
                .as_ref()
                .is_err_and(|error| error.starts_with("media_probe_reported_errors:")),
            "{truncated:?}"
        );
    }
}

#[cfg(test)]
mod command_tests {
    use super::*;

    #[tokio::test]
    async fn command_preserves_exit_status_and_drains_both_full_pipes() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "i=0; while [ $i -lt 10000 ]; do printf 'out\\n'; printf 'err\\n' >&2; i=$((i+1)); done; exit 7"]);
        let output = run_command(&mut command, Duration::from_secs(5))
            .await
            .unwrap();
        assert_eq!(output.status.code(), Some(7));
        assert_eq!(output.stdout, b"out\n".repeat(10000));
        assert_eq!(output.stderr, b"err\n".repeat(10000));
    }

    #[tokio::test]
    async fn command_times_out_while_the_direct_child_is_running() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "exec sleep 2"]);
        let started = std::time::Instant::now();
        assert_eq!(
            run_command(&mut command, Duration::from_millis(100))
                .await
                .err()
                .as_deref(),
            Some("process_timeout")
        );
        assert!(started.elapsed() < Duration::from_secs(1));
    }

    #[tokio::test]
    async fn command_deadline_includes_pipes_inherited_by_descendants() {
        let mut command = Command::new("/bin/sh");
        command.args(["-c", "sleep 2 & exit 0"]);
        let started = std::time::Instant::now();
        let result = run_command(&mut command, Duration::from_millis(100)).await;
        assert_eq!(result.err().as_deref(), Some("process_timeout"));
        assert!(
            started.elapsed() < Duration::from_secs(1),
            "pipe EOF must not extend the deadline"
        );
    }
}
