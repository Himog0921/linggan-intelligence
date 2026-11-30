//! `audio_extract` 遇到「没有可抽的音频」时以观察结论收尾，而不是重试三次后终局失败。
//!
//! 2026-11-30 生产：325 条 `audio_extract` 终局失败，ffmpeg 报「at least one of its streams
//! received no packets」。本机复现得到两种形状，它们要分开记原因：
//! - 容器没有声明音轨（ffmpeg 报「Output file does not contain any stream」）→ `no_audio_stream_observed`；
//! - 声明了音轨却一个音频包都没有 → `no_audio_packets_observed`。
//!
//! 这组用例跑真实的 `linggan-media-worker --jobs-file`、真实的 ffmpeg/ffprobe 与隔离 PostgreSQL，
//! 夹具视频由本机 ffmpeg 现场生成，不读任何真实素材。需要 PATH 上有 ffmpeg 与 ffprobe。
#[path = "../../../crates/evidence/tests/support/material_fixture.rs"]
#[allow(dead_code)]
mod fixture;

use fixture::{proof_database, submit_package};
use linggan_evidence::{admit_media_blob, ensure_media_processing_work};
use sha2::{Digest, Sha256};
use sqlx::Row;
use std::path::{Path, PathBuf};
use std::process::Command;
use uuid::Uuid;

const MEDIA_WORKER_BINARY: &str = env!("CARGO_BIN_EXE_linggan-media-worker");

fn tool(name: &str) -> String {
    let output = Command::new("/usr/bin/which")
        .arg(name)
        .output()
        .expect("which is runnable");
    assert!(
        output.status.success(),
        "{name} must be on PATH for this proof; a missing tool is not a pass"
    );
    String::from_utf8(output.stdout).unwrap().trim().to_owned()
}

fn ffmpeg(ffmpeg: &str, args: &[&str]) {
    let status = Command::new(ffmpeg)
        .args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"])
        .args(args)
        .status()
        .expect("ffmpeg is runnable");
    assert!(status.success(), "fixture generation failed: {args:?}");
}

/// 三段夹具：无音轨、声明了音轨但没有包、正常音轨。
fn generate_fixtures(ffmpeg_path: &str, dir: &Path) -> [(PathBuf, &'static str); 3] {
    let video = dir.join("video-only.mp4");
    let audio = dir.join("audio.m4a");
    let empty = dir.join("empty-audio.mkv");
    let good = dir.join("with-audio.mp4");
    let video_arg = video.to_str().unwrap();
    let audio_arg = audio.to_str().unwrap();
    ffmpeg(
        ffmpeg_path,
        &[
            "-f",
            "lavfi",
            "-i",
            "testsrc=d=1:s=64x64",
            "-c:v",
            "mpeg4",
            video_arg,
        ],
    );
    ffmpeg(
        ffmpeg_path,
        &[
            "-f",
            "lavfi",
            "-i",
            "sine=f=440:d=1",
            "-c:a",
            "aac",
            audio_arg,
        ],
    );
    // mkv 保留没有包的音轨声明（mp4／mov 的封装器会把空轨直接丢掉，那就成了「无音轨」）。
    ffmpeg(
        ffmpeg_path,
        &[
            "-i",
            video_arg,
            "-i",
            audio_arg,
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c",
            "copy",
            "-bsf:a",
            "noise=drop=1",
            empty.to_str().unwrap(),
        ],
    );
    ffmpeg(
        ffmpeg_path,
        &[
            "-i",
            video_arg,
            "-i",
            audio_arg,
            "-map",
            "0:v",
            "-map",
            "1:a",
            "-c",
            "copy",
            good.to_str().unwrap(),
        ],
    );
    [
        (video, "video/mp4"),
        (empty, "video/x-matroska"),
        (good, "video/mp4"),
    ]
}

/// 经既有媒体链准入一段视频（产生 thumbnail／audio_extract／asr 三条作业），返回 audio_extract 作业。
async fn admit_video(
    database: &linggan_storage_postgres::Database,
    media_root: &Path,
    index: usize,
    source: &Path,
    mime_type: &str,
) -> Uuid {
    let bytes = std::fs::read(source).expect("fixture bytes are readable");
    let sha256: String = Sha256::digest(&bytes)
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let storage_key = format!("blobs/{}/{}", &sha256[..2], sha256);
    let target = media_root.join(&storage_key);
    std::fs::create_dir_all(target.parent().unwrap()).unwrap();
    std::fs::write(&target, &bytes).unwrap();
    let content_id = format!("note-audio-extract-{index}");
    let slot_key = format!("xhs:{content_id}:video:1");
    let observation_ref = Uuid::new_v4();
    let uri = format!("https://media.example/audio-extract-{index}.bin");
    submit_package(
        database,
        "media_slots",
        serde_json::json!({"contentExternalId":content_id}),
        serde_json::json!({
            "kind":"media_slot","slotKey":slot_key,"observationRef":observation_ref,
            "slot":{"role":"video","ordinal":1},
            "observation":{"externalUri":uri,"candidateUris":[uri],"observedAt":"2026-08-28T10:00:00Z"},
            "sourceObject":{"platform":"xhs","type":"content","externalId":content_id}
        }),
    )
    .await;
    admit_media_blob(
        database,
        observation_ref,
        &sha256,
        mime_type,
        i64::try_from(bytes.len()).unwrap(),
        &storage_key,
    )
    .await
    .expect("the fixture video materializes through the existing media chain");
    sqlx::query_scalar(
        "SELECT job_ref FROM linggan_media_processing_job \
         WHERE blob_sha256=$1 AND processor_kind='audio_extract'",
    )
    .bind(&sha256)
    .fetch_one(database.pool())
    .await
    .expect("admission queued one audio_extract job")
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness, ffmpeg and ffprobe"]
async fn audio_extract_records_absent_audio_as_an_observation_not_a_failure() {
    let ffmpeg_path = tool("ffmpeg");
    let ffprobe_path = tool("ffprobe");
    let schema = "audio_extract_absent_audio";
    let database = proof_database(schema).await;
    let workdir = std::env::temp_dir().join(format!("linggan-audio-extract-{}", Uuid::new_v4()));
    let fixtures_dir = workdir.join("fixtures");
    let media_root = workdir.join("media");
    std::fs::create_dir_all(&fixtures_dir).unwrap();
    std::fs::create_dir_all(&media_root).unwrap();
    let [
        (no_stream, no_stream_mime),
        (no_packets, no_packets_mime),
        (good, good_mime),
    ] = generate_fixtures(&ffmpeg_path, &fixtures_dir);

    let no_stream_job = admit_video(&database, &media_root, 1, &no_stream, no_stream_mime).await;
    let no_packets_job = admit_video(&database, &media_root, 2, &no_packets, no_packets_mime).await;
    let good_job = admit_video(&database, &media_root, 3, &good, good_mime).await;
    // 截断的容器：ffprobe 照样退出 0、给出空的包列表，同时在 stderr 报「File ended prematurely」。
    // 这时的空列表不是观察结论，必须走失败重试，不能记成「没有音频包」。
    let truncated = fixtures_dir.join("truncated-empty-audio.mkv");
    let bytes = std::fs::read(&no_packets).unwrap();
    std::fs::write(&truncated, &bytes[..bytes.len() / 2]).unwrap();
    let truncated_job = admit_video(&database, &media_root, 4, &truncated, no_packets_mime).await;
    ensure_media_processing_work(&database).await.unwrap();

    let url = std::env::var("LOCAL_001_PROOF_DATABASE_URL").expect("proof URL is supplied");
    let run = |name: &str, jobs: Vec<Uuid>| {
        let jobs_file = workdir.join(format!("{name}.json"));
        std::fs::write(&jobs_file, serde_json::to_vec(&jobs).unwrap()).unwrap();
        let output = Command::new(MEDIA_WORKER_BINARY)
            .arg("--jobs-file")
            .arg(&jobs_file)
            .env(
                "LINGGAN_LOCAL_DATABASE_URL",
                format!("{url}?options=-csearch_path%3D{schema}"),
            )
            .env("LINGGAN_LOCAL_MEDIA_ROOT", &media_root)
            .env("LINGGAN_FFMPEG_COMMAND", &ffmpeg_path)
            .env("LINGGAN_FFPROBE_COMMAND", &ffprobe_path)
            .output()
            .expect("the media worker binary runs");
        let log = format!(
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        (output.status.success(), log)
    };
    let (succeeded, log) = run("absent", vec![no_stream_job, no_packets_job, good_job]);
    assert!(succeeded, "all three jobs finish without a failure: {log}");

    for (job_ref, reason) in [
        (no_stream_job, "no_audio_stream_observed"),
        (no_packets_job, "no_audio_packets_observed"),
    ] {
        let row = sqlx::query(
            "SELECT work.state,work.attempt_count,work.last_error, \
                    (SELECT count(*) FROM linggan_media_derivative d WHERE d.job_ref=work.job_ref) AS derivatives, \
                    (SELECT e.state||':'||coalesce(e.reason,'') FROM linggan_media_processing_job_event e \
                      WHERE e.job_ref=work.job_ref ORDER BY e.occurred_at DESC LIMIT 1) AS last_event \
             FROM linggan_media_processing_work work WHERE work.job_ref=$1",
        )
        .bind(job_ref)
        .fetch_one(database.pool())
        .await
        .unwrap();
        assert_eq!(
            row.get::<String, _>("state"),
            "completed",
            "{reason}: {log}"
        );
        assert_eq!(
            row.get::<i32, _>("attempt_count"),
            1,
            "{reason}: one attempt, no retries"
        );
        assert_eq!(row.get::<Option<String>, _>("last_error"), None);
        assert_eq!(
            row.get::<i64, _>("derivatives"),
            0,
            "{reason}: nothing is invented"
        );
        assert_eq!(
            row.get::<String, _>("last_event"),
            format!("succeeded:{reason}")
        );
    }
    // 对照：有音频的照常抽出一段 WAV。
    let good_row = sqlx::query(
        "SELECT work.state,(SELECT derivative_kind FROM linggan_media_derivative d WHERE d.job_ref=work.job_ref) AS kind \
         FROM linggan_media_processing_work work WHERE work.job_ref=$1",
    )
    .bind(good_job)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(good_row.get::<String, _>("state"), "completed");
    assert_eq!(
        good_row.get::<Option<String>, _>("kind").as_deref(),
        Some("audio")
    );

    let (succeeded, log) = run("truncated", vec![truncated_job]);
    assert!(
        !succeeded,
        "a probe that reported errors is a failure: {log}"
    );
    let row = sqlx::query(
        "SELECT work.state,work.attempt_count,work.last_error, \
                EXISTS(SELECT 1 FROM linggan_media_processing_job_event e \
                       WHERE e.job_ref=work.job_ref AND e.state='succeeded') AS succeeded \
         FROM linggan_media_processing_work work WHERE work.job_ref=$1",
    )
    .bind(truncated_job)
    .fetch_one(database.pool())
    .await
    .unwrap();
    assert_eq!(row.get::<String, _>("state"), "retry_wait", "{log}");
    assert_eq!(row.get::<i32, _>("attempt_count"), 1);
    assert!(
        row.get::<Option<String>, _>("last_error")
            .is_some_and(|error| error.contains("media_probe_reported_errors")),
        "{log}"
    );
    assert!(
        !row.get::<bool, _>("succeeded"),
        "no observation is recorded"
    );
    std::fs::remove_dir_all(&workdir).ok();
}
