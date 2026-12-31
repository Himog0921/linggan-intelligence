//! 存量重排：把旧版本处理器做过的作业，按当前版本重新排一遍。
//!
//! 2026-09-17。为什么必须先抬版本号、为什么重排是追加而不是覆盖，见
//! `crates/evidence/src/material_processing.rs` 里 `processor_version_for_kind` 的说明。
//! 这组用例钉住的是重排本身容易出错的四件事：**只补旧版**（不重排没有新版本的那两类、
//! 也不碰没点名的类）、**幂等**（重复运行是 0 条而不是报错）、**同一个键上多个旧版本只补一条**
//! （两条源行会长出同一个唯一键）、**排出来的作业真的会被 worker 领走**（不是排完就没人管）。
//!
//! 版本号在用例里**刻意重写一遍**（`BASELINE`/`CURRENT`），不从生产代码导出：抬版本号是一次
//! 需要想清楚存量怎么办的改动，用例要能独立发现「有人改了版本号却没同步这组断言」。

#[allow(unused_imports)]
use crate::material_fixture as fixture;

use fixture::{proof_database, submit_package};
use linggan_evidence::{
    MediaProcessingClaimOutcome, ProducerRuntimeError, admit_media_blob,
    claim_media_processing_work, ensure_media_processing_work, processor_version_for_kind,
    requeue_outdated_processor_jobs, requeue_terminal_failure_jobs,
};
use linggan_storage_postgres::Database;
use sqlx::Row;
use uuid::Uuid;

/// 与生产版本注册表独立核对：当前 OCR local-v5，ASR local-v3。
const BASELINE: &str = "local-v1";
const CURRENT: &str = "local-v5";
const ASR_CURRENT: &str = "local-v3";
/// 重排出来的作业在事件流里的理由，与摄取路径的 `queued_for_local_processor` 分开。
const REQUEUE_REASON: &str = "requeued_after_processor_version_upgrade";

/// 重排的来源是「库里已经躺着的那条旧作业」。重排工具自己不造这种行——它们都是当初摄取时
/// 按旧版本准入的。所以这里绕过准入直接写一条旧版本作业，把「存量」这件事还原出来。
async fn insert_outdated_job(
    database: &Database,
    blob_sha256: &str,
    slot_key: &str,
    processor_kind: &str,
    processor_version: &str,
) -> Uuid {
    let job_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_media_processing_job \
         (job_ref,blob_sha256,slot_key,processor_kind,processor_version,input_scope) \
         VALUES($1,$2,$3,$4,$5,'full_blob')",
    )
    .bind(job_ref)
    .bind(blob_sha256)
    .bind(slot_key)
    .bind(processor_kind)
    .bind(processor_version)
    .execute(database.pool())
    .await
    .expect("an already-admitted style job row is insertable");
    job_ref
}

async fn jobs_of(database: &Database, processor_kind: &str, processor_version: &str) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT job_ref FROM linggan_media_processing_job \
         WHERE processor_kind=$1 AND processor_version=$2",
    )
    .bind(processor_kind)
    .bind(processor_version)
    .fetch_all(database.pool())
    .await
    .expect("jobs are readable")
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn retired_legacy_ocr_is_never_queued_or_claimed_again() {
    let database = proof_database("retired_ocr_cannot_claim").await;
    let (blob_sha256, slot_key) = seed_media_without_jobs(&database, 81, "image").await;
    let job_ref =
        insert_outdated_job(&database, &blob_sha256, &slot_key, "image_ocr", BASELINE).await;
    sqlx::query(
        "INSERT INTO linggan_media_ocr_retirement(retired_job_ref,reason) \
         VALUES($1,'tesseract_replaced_by_paddleocr')",
    )
    .bind(job_ref)
    .execute(database.pool())
    .await
    .expect("the historical OCR job is retired before worker queueing");

    assert_eq!(
        ensure_media_processing_work(&database).await.unwrap(),
        0,
        "a retired OCR job must not create new mutable processing work"
    );
    let outcome = claim_media_processing_work(&database, Uuid::new_v4(), &kinds(&["image_ocr"]))
        .await
        .expect("claim query is readable");
    assert!(
        matches!(outcome, MediaProcessingClaimOutcome::Idle),
        "the retired job must never be leased to the Paddle worker: {outcome:?}"
    );
}

async fn job_row(database: &Database, job_ref: Uuid) -> (String, Option<String>, String, String) {
    let row = sqlx::query(
        "SELECT blob_sha256,slot_key,processor_version,input_scope \
         FROM linggan_media_processing_job WHERE job_ref=$1",
    )
    .bind(job_ref)
    .fetch_one(database.pool())
    .await
    .expect("the job is readable");
    (
        row.get("blob_sha256"),
        row.get("slot_key"),
        row.get("processor_version"),
        row.get("input_scope"),
    )
}

async fn event_rows(database: &Database, job_ref: Uuid) -> Vec<(String, Option<String>)> {
    let rows = sqlx::query(
        "SELECT state,reason FROM linggan_media_processing_job_event WHERE job_ref=$1 \
         ORDER BY occurred_at",
    )
    .bind(job_ref)
    .fetch_all(database.pool())
    .await
    .expect("events are readable");
    rows.iter()
        .map(|row| (row.get("state"), row.get("reason")))
        .collect()
}

/// 这次重排真正新排出来的那一条：前后两次取当前版本作业，差集就是它。
/// 不能拿「不是那条旧的」来认——准入时本来就已经有一条当前版本的作业了。
async fn enqueued_by(
    database: &Database,
    processor_kind: &str,
    processor_version: &str,
    before: &[Uuid],
) -> Uuid {
    *jobs_of(database, processor_kind, processor_version)
        .await
        .iter()
        .find(|job_ref| !before.contains(job_ref))
        .expect("the requeue added exactly one job of this kind")
}

/// 让一条作业看起来「已经做过了」。`linggan_media_processing_work` 是那张**可变**的控制表
/// （没有只追加触发器，证据表才有），所以这不是在改证据——它是把生产库里的存量状态还原出来：
/// 那边 2243 条 `image_ocr` 全是 `completed`，可领的活只该是这次新排出来的。
async fn mark_work_completed(database: &Database, job_ref: Uuid) {
    let updated = sqlx::query(
        "UPDATE linggan_media_processing_work SET state='completed',completed_at=scope_001_now(), \
         updated_at=scope_001_now() WHERE job_ref=$1 AND state='pending'",
    )
    .bind(job_ref)
    .execute(database.pool())
    .await
    .expect("the mutable control row accepts a terminal state");
    assert_eq!(updated.rows_affected(), 1, "the job had a pending work row");
}

/// 造一张图：经既有媒体链产生 `thumbnail` 与 `image_ocr` 两条作业。
async fn seed_image(database: &Database, index: usize) -> (String, String) {
    let content_id = format!("note-requeue-image-{index}");
    let slot_key = format!("xhs:{content_id}:image:1");
    let observation_ref = Uuid::new_v4();
    let uri = format!("https://media.example/requeue-image-{index}.jpg");
    submit_package(
        database,
        "media_slots",
        serde_json::json!({"contentExternalId":content_id}),
        serde_json::json!({
            "kind":"media_slot",
            "slotKey":slot_key,
            "observationRef":observation_ref,
            "slot":{"role":"image","ordinal":1},
            "observation":{
                "externalUri":uri,"candidateUris":[uri],"observedAt":"2026-08-28T10:00:00Z"
            },
            "sourceObject":{"platform":"xhs","type":"content","externalId":content_id}
        }),
    )
    .await;
    let sha256 = format!("{:064x}", index);
    admit_media_blob(
        database,
        observation_ref,
        &sha256,
        "image/jpeg",
        4096,
        &format!("blobs/{}/{}", &sha256[..2], sha256),
    )
    .await
    .expect("an image materializes through the existing media chain");
    (sha256, slot_key)
}

/// 造一段视频：经既有媒体链产生 `thumbnail`、`audio_extract`、`asr` 三条作业。
async fn seed_video(database: &Database, index: usize) -> (String, String) {
    let content_id = format!("note-requeue-video-{index}");
    let slot_key = format!("xhs:{content_id}:video:1");
    let observation_ref = Uuid::new_v4();
    let uri = format!("https://media.example/requeue-video-{index}.mp4");
    submit_package(
        database,
        "media_slots",
        serde_json::json!({"contentExternalId":content_id}),
        serde_json::json!({
            "kind":"media_slot",
            "slotKey":slot_key,
            "observationRef":observation_ref,
            "slot":{"role":"video","ordinal":1},
            "observation":{
                "externalUri":uri,"candidateUris":[uri],"observedAt":"2026-08-28T10:00:00Z"
            },
            "sourceObject":{"platform":"xhs","type":"content","externalId":content_id}
        }),
    )
    .await;
    let sha256 = format!("{:064x}", index);
    admit_media_blob(
        database,
        observation_ref,
        &sha256,
        "video/mp4",
        8192,
        &format!("blobs/{}/{}", &sha256[..2], sha256),
    )
    .await
    .expect("a video materializes through the existing media chain");
    (sha256, slot_key)
}

/// 造一条**只有旧版本作业**的媒体键——也就是生产库今天的形状。
///
/// 这里不能用 `seed_image`／`seed_video`：那两条路会经准入**当场**建出当前版本的
/// `image_ocr`／`asr`，键上从此就有了一条 `local-v2`。而重排的判据正是
/// 「这个键上还没有当前版本」——于是它**正确地**一条都不排，用例却以为自己测到了存量。
/// 第一版就是这么写的，7 条断言在隔离库上全红（`left: 0, right: 1`）。
///
/// 所以刻意用一个**不派生任何处理器**的字节类型来种：`processors_for_mime` 只认 `image/`
/// 与 `video/`，别的一律返回空表。槽位、字节、素材照常建出来（下面的外键要靠它们），
/// 键上却只留着用例自己插进去的那条旧作业。字节类型与作业种类在这里不匹配是有意的：
/// 这一组用例量的是**重排的键运算**，不是媒体类型派发。
async fn seed_media_without_jobs(
    database: &Database,
    index: usize,
    slot_role: &str,
) -> (String, String) {
    let content_id = format!("note-requeue-legacy-{index}");
    let slot_key = format!("xhs:{content_id}:{slot_role}:1");
    let observation_ref = Uuid::new_v4();
    let uri = format!("https://media.example/requeue-legacy-{index}.bin");
    submit_package(
        database,
        "media_slots",
        serde_json::json!({"contentExternalId":content_id}),
        serde_json::json!({
            "kind":"media_slot",
            "slotKey":slot_key,
            "observationRef":observation_ref,
            "slot":{"role":slot_role,"ordinal":1},
            "observation":{
                "externalUri":uri,"candidateUris":[uri],"observedAt":"2026-08-28T10:00:00Z"
            },
            "sourceObject":{"platform":"xhs","type":"content","externalId":content_id}
        }),
    )
    .await;
    let sha256 = format!("{:064x}", index);
    admit_media_blob(
        database,
        observation_ref,
        &sha256,
        "application/octet-stream",
        4096,
        &format!("blobs/{}/{}", &sha256[..2], sha256),
    )
    .await
    .expect("a jobless media key materializes through the existing media chain");
    let jobs: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_media_processing_job WHERE blob_sha256=$1",
    )
    .bind(&sha256)
    .fetch_one(database.pool())
    .await
    .expect("jobs are readable");
    assert_eq!(jobs, 0, "这条种子只该留下键，不该留下任何作业");
    (sha256, slot_key)
}

/// 造一条**素材从没进过库**的媒体键——生产里那 369 条的形状：槽位与字节都在，素材行不在。
///
/// 不能用 `seed_media_without_jobs`：媒体车道按包的 target 调 `ensure_content`，素材行必然跟着
/// 槽位一起出现（`material_media.rs` 的 `insert` → `material_admission.rs` 的 `ensure_content`）。
/// 也不能事后把那两行删掉——`linggan_material_content` 与 `linggan_material_media_origin` 都受
/// 追加式触发器保护（`0004` 的 `linggan_plugin_runtime_forbid_mutation`，BEFORE UPDATE OR DELETE；
/// 2026-09-17 本用例第一版正是死在这里）。所以这里按 `material_media_postgres.rs` 已有的写法直接
/// 建槽位与观察行，**不给它素材**：字节可读、槽位在、素材行不在——认领读输入时那条 INNER JOIN
/// 落空，与生产一模一样。
async fn seed_media_key_without_its_material(
    database: &Database,
    index: usize,
) -> (String, String) {
    let content_id = format!("note-requeue-never-admitted-{index}");
    let slot_key = format!("xhs:{content_id}:image:1");
    // 槽位与观察行都得挂在一条真实包上（`first_package_ref`／`package_ref` 都是外键）。借一条已有的
    // 包即可：它记的是「谁先看见了这个键」，与素材有没有入库是两件事——生产里也一样。
    let package_ref: Uuid = sqlx::query_scalar(
        "SELECT package_ref FROM linggan_runtime_capture_package ORDER BY accepted_at,package_ref LIMIT 1",
    )
    .fetch_one(database.pool())
    .await
    .expect("本用例先造过真实包，这里借得到一条");
    sqlx::query(
        "INSERT INTO linggan_media_slot \
         (slot_key,platform,content_external_id,role,ordinal,first_package_ref) \
         VALUES($1,'xhs',$2,'image',1,$3)",
    )
    .bind(&slot_key)
    .bind(&content_id)
    .bind(package_ref)
    .execute(database.pool())
    .await
    .expect("槽位只受追加式约束，可插入");
    let observation_ref = Uuid::new_v4();
    sqlx::query(
        "INSERT INTO linggan_media_observation \
         (observation_ref,slot_key,package_ref,observed_external_uri,observed_at) \
         VALUES($1,$2,$3,$4,'2026-08-28T10:00:00Z')",
    )
    .bind(observation_ref)
    .bind(&slot_key)
    .bind(package_ref)
    .bind(format!("https://media.example/requeue-legacy-{index}.bin"))
    .execute(database.pool())
    .await
    .expect("观察行只受追加式约束，可插入");
    let sha256 = format!("{:064x}", index);
    admit_media_blob(
        database,
        observation_ref,
        &sha256,
        "application/octet-stream",
        4096,
        &format!("blobs/{}/{}", &sha256[..2], sha256),
    )
    .await
    .expect("字节经既有媒体链落库");
    let content_rows: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_material_content \
         WHERE platform='xhs' AND content_external_id=$1",
    )
    .bind(&content_id)
    .fetch_one(database.pool())
    .await
    .expect("素材表可读");
    assert_eq!(
        content_rows, 0,
        "这条槽位的素材必须从没进过库，否则用例测的不是目标形状"
    );
    (sha256, slot_key)
}

fn kinds(names: &[&str]) -> Vec<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

/// 准入这条路自己就得用当前版本：不这么做，新采的字节会一进来就是「旧版」，
/// 于是「重排」会把它再跑一遍，而库里从此同时躺着两代同名结果。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn admission_uses_the_registered_version_per_kind() {
    let database = proof_database("media_requeue_admission_versions").await;
    seed_image(&database, 1).await;
    seed_video(&database, 2).await;

    // 一次问全表，而不是逐个种类问——逐种类问的话，**漏掉一个种类**（比如将来新增了
    // 第六种处理器）不会有任何断言变红，这组断言会安静地少守一格。
    let rows = sqlx::query(
        "SELECT processor_kind,processor_version FROM linggan_media_processing_job \
         ORDER BY processor_kind,processor_version",
    )
    .fetch_all(database.pool())
    .await
    .expect("jobs are readable");
    let versions: Vec<(String, String)> = rows
        .iter()
        .map(|row| (row.get("processor_kind"), row.get("processor_version")))
        .collect();
    assert_eq!(
        versions,
        vec![
            // 一张图 + 一段视频：两个 thumbnail，视频额外生成三条作业。
            ("asr".to_owned(), ASR_CURRENT.to_owned()),
            ("audio_extract".to_owned(), BASELINE.to_owned()),
            ("thumbnail".to_owned(), BASELINE.to_owned()),
            ("thumbnail".to_owned(), BASELINE.to_owned()),
        ],
        "准入这条路必须按 `processor_version_for_kind` 逐类取版本：asr 抬到 {ASR_CURRENT}，\
         没变的两类**不许**跟着抬——抬了就会凭空多出一轮谁也没要求过的重跑；视频画面文字已下线，不再准入"
    );
}

/// 只补旧版：没点名的类一条不动；点了名但本来就没有新版本的那两类，一条也不排。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn requeue_covers_only_the_outdated_jobs_of_the_named_kinds() {
    let database = proof_database("media_requeue_scope").await;
    let (image_sha, image_slot) = seed_media_without_jobs(&database, 1, "image").await;
    let (video_sha, video_slot) = seed_media_without_jobs(&database, 2, "video").await;
    insert_outdated_job(&database, &image_sha, &image_slot, "image_ocr", BASELINE).await;
    insert_outdated_job(&database, &video_sha, &video_slot, "asr", BASELINE).await;
    // 行为没变的两类也各放一条旧作业：要点名的类里有一类「本来就没有新版本」，
    // 那一条要在点了名之后**一条都不多**，而不是靠它压根不存在来蒙混过关。
    insert_outdated_job(&database, &image_sha, &image_slot, "thumbnail", BASELINE).await;
    insert_outdated_job(
        &database,
        &video_sha,
        &video_slot,
        "audio_extract",
        BASELINE,
    )
    .await;

    let error = requeue_outdated_processor_jobs(&database, &kinds(&["image_ocr"]), false)
        .await
        .expect_err("local still-image recognition has been retired");
    assert!(error.to_string().contains("image_ocr"));
    assert_eq!(jobs_of(&database, "image_ocr", CURRENT).await.len(), 0);
    assert_eq!(jobs_of(&database, "image_ocr", BASELINE).await.len(), 1);

    // 没点名的三类：一条不动。
    for (kind, version) in [("asr", BASELINE), ("asr", ASR_CURRENT)] {
        let expected = usize::from(version == BASELINE);
        assert_eq!(
            jobs_of(&database, kind, version).await.len(),
            expected,
            "{kind} @{version}"
        );
    }

    // 转录：点名后补出一条。
    let summary = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), false)
        .await
        .expect("asr is registered");
    assert_eq!(summary[0].enqueued_jobs, 1);
    assert_eq!(jobs_of(&database, "asr", ASR_CURRENT).await.len(), 1);
    assert_eq!(jobs_of(&database, "asr", BASELINE).await.len(), 1);

    // 行为没变的两类：目标版本就是它们已经躺着的版本，点了名也一条都排不出来。
    let summary =
        requeue_outdated_processor_jobs(&database, &kinds(&["thumbnail", "audio_extract"]), false)
            .await
            .expect("both kinds are registered");
    assert_eq!(summary[0].target_version, BASELINE);
    assert_eq!(summary[1].target_version, BASELINE);
    assert_eq!(summary[0].enqueued_jobs, 0);
    assert_eq!(summary[1].enqueued_jobs, 0);
    assert_eq!(jobs_of(&database, "thumbnail", BASELINE).await.len(), 1);
    assert_eq!(jobs_of(&database, "audio_extract", BASELINE).await.len(), 1);
}

/// 补出来的作业与旧的那条同键、只差版本号，并且带上一条与摄取路径分开记的 `pending` 事件。
/// 读路径取作业的最后一条事件当状态（`material_media_read.rs`），少了它界面会显示成没有状态。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn requeue_preserves_the_job_keys_and_writes_one_pending_event() {
    let database = proof_database("media_requeue_event").await;
    let (sha256, slot_key) = seed_media_without_jobs(&database, 1, "video").await;
    let outdated = insert_outdated_job(&database, &sha256, &slot_key, "asr", BASELINE).await;

    let before = jobs_of(&database, "asr", ASR_CURRENT).await;
    requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), false)
        .await
        .expect("the named kind is registered");
    let enqueued = enqueued_by(&database, "asr", ASR_CURRENT, &before).await;

    let (blob, slot, version, scope) = job_row(&database, enqueued).await;
    assert_eq!(blob, sha256);
    assert_eq!(slot.as_deref(), Some(slot_key.as_str()));
    assert_eq!(version, ASR_CURRENT);
    assert_eq!(scope, "full_blob");
    assert_eq!(
        event_rows(&database, enqueued).await,
        vec![("pending".to_owned(), Some(REQUEUE_REASON.to_owned()))]
    );
    // 旧那条作业原样留着：重排是追加，不是替换。
    let (_, _, old_version, _) = job_row(&database, outdated).await;
    assert_eq!(old_version, BASELINE);
}

/// 幂等：同一件事跑第二遍是 0 条，不是报错——生产上这条工具要能安全地重跑。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn requeue_is_idempotent() {
    let database = proof_database("media_requeue_idempotent").await;
    let (sha256, slot_key) = seed_media_without_jobs(&database, 1, "video").await;
    insert_outdated_job(&database, &sha256, &slot_key, "asr", BASELINE).await;

    let first = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), false)
        .await
        .expect("the named kind is registered");
    let second = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), false)
        .await
        .expect("a second run is not an error");
    assert_eq!(first[0].enqueued_jobs, 1);
    assert_eq!(second[0].enqueued_jobs, 0);
    assert_eq!(jobs_of(&database, "asr", ASR_CURRENT).await.len(), 1);
    assert_eq!(jobs_of(&database, "asr", BASELINE).await.len(), 1);
}

/// 同一个键上躺着两个旧版本（抬过不止一次版本时会出现）：只补一条。
/// 两条源行会长出**同一个唯一键**，一条语句里插两遍同键的行会当场违反唯一约束、整句失败。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn requeue_adds_one_job_when_one_key_holds_several_older_versions() {
    let database = proof_database("media_requeue_two_older_versions").await;
    let (sha256, slot_key) = seed_media_without_jobs(&database, 1, "video").await;
    // 两个都必须是登记过的旧版本：未登记的版本会让重排整次拒绝（见文件末尾的用例）。
    insert_outdated_job(&database, &sha256, &slot_key, "asr", BASELINE).await;
    insert_outdated_job(&database, &sha256, &slot_key, "asr", "local-v2").await;

    let summary = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), false)
        .await
        .expect("two older versions on one key do not break the statement");
    assert_eq!(summary[0].enqueued_jobs, 1);
    assert_eq!(jobs_of(&database, "asr", ASR_CURRENT).await.len(), 1);
    // 两个旧版本都原样留着。
    assert_eq!(jobs_of(&database, "asr", BASELINE).await.len(), 1);
    assert_eq!(jobs_of(&database, "asr", "local-v2").await.len(), 1);
}

/// 排出来只是「插了作业」；它真的会被 worker 领走才算数。可认领的 work 行由 worker 每 tick 的
/// `ensure_media_processing_work` 投影，认领仍走 `claim_media_processing_work`（含 0088 的并发闸）。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn requeued_jobs_become_claimable_work() {
    let database = proof_database("media_requeue_claimable").await;
    let (sha256, slot_key) = seed_media_without_jobs(&database, 1, "video").await;
    let outdated = insert_outdated_job(&database, &sha256, &slot_key, "asr", BASELINE).await;
    ensure_media_processing_work(&database)
        .await
        .expect("every job becomes runnable work");
    // 存量在库里的样子：那两条都已经做过了，可领的活只该是重排出来的那条。
    for job_ref in jobs_of(&database, "asr", ASR_CURRENT).await {
        mark_work_completed(&database, job_ref).await;
    }
    mark_work_completed(&database, outdated).await;
    let before = jobs_of(&database, "asr", ASR_CURRENT).await;

    let summary = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), false)
        .await
        .expect("the named kind is registered");
    assert_eq!(summary[0].enqueued_jobs, 1);
    let enqueued = enqueued_by(&database, "asr", ASR_CURRENT, &before).await;
    ensure_media_processing_work(&database)
        .await
        .expect("the requeued job becomes runnable work");

    let claim = match claim_media_processing_work(&database, Uuid::new_v4(), &kinds(&["asr"]))
        .await
        .expect("the claim is readable")
    {
        MediaProcessingClaimOutcome::Claimed(claim) => claim,
        other => panic!("the requeued job is claimable: {other:?}"),
    };
    assert_eq!(claim.job_ref, enqueued);
    assert_eq!(claim.processor_kind, "asr");
    assert_eq!(claim.processor_version, ASR_CURRENT);
    assert_eq!(claim.blob_sha256, sha256);
}

/// 素材已经不在库里的那条作业：**只退它一条**，而且不许堵住后面的人。
///
/// 2026-09-17 线上事故的形状。重排出来的 2442 条里有 369 条的素材行不在库里（那批字节的详情
/// 从未入库：既没有 `content_detail` 包，也没有 `linggan_material_media_origin` 行），它们按
/// `created_at` 排在队首。而认领读输入用的是 `fetch_one`——一句 `RowNotFound` 打断整个 tick，
/// 后面 2000 多条谁也领不到，日志里只留下一行 `claim failed`。
///
/// 这条用例把当时的两件事一起钉住：队首那条要**退休**（状态、理由、事件三处都留痕，且不伪造
/// 尝试次数），它后面那条照样领得到。
///
/// 素材不在的那条按生产的样子**造**（`seed_media_key_without_its_material`）：素材行从没建过，
/// 不是建了再删——那两行受追加式触发器保护，删不掉，生产里也没发生过删除。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn a_requeued_job_without_its_material_is_retired_without_blocking_the_queue() {
    let database = proof_database("media_requeue_missing_material").await;
    let (healthy_sha, healthy_slot) = seed_media_without_jobs(&database, 2, "video").await;
    let (missing_sha, missing_slot) = seed_media_key_without_its_material(&database, 1).await;
    let missing_v1 =
        insert_outdated_job(&database, &missing_sha, &missing_slot, "asr", BASELINE).await;
    let healthy_v1 =
        insert_outdated_job(&database, &healthy_sha, &healthy_slot, "asr", BASELINE).await;
    let before = jobs_of(&database, "asr", ASR_CURRENT).await;
    let summary = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), false)
        .await
        .expect("the named kind is registered");
    assert_eq!(
        summary[0].enqueued_jobs, 2,
        "两条存量各排出一条当前版本作业"
    );
    ensure_media_processing_work(&database)
        .await
        .expect("every job becomes runnable work");
    // 存量在库里的样子：两条旧作业都已经做过了（生产那边 738 条 v1 全是 completed）。
    mark_work_completed(&database, missing_v1).await;
    mark_work_completed(&database, healthy_v1).await;

    // 认出新排出来的两条，按槽位分开——一条的素材不在库里，一条正常。
    let mut missing_job = None;
    let mut healthy_job = None;
    for job_ref in jobs_of(&database, "asr", ASR_CURRENT).await {
        if before.contains(&job_ref) {
            continue;
        }
        let slot_key = job_row(&database, job_ref).await.1;
        if slot_key.as_deref() == Some(missing_slot.as_str()) {
            missing_job = Some(job_ref);
        } else {
            healthy_job = Some(job_ref);
        }
    }
    let missing_job = missing_job.expect("重排给素材不在库里的那个槽位也排了一条");
    let healthy_job = healthy_job.expect("重排给正常的槽位也排了一条");

    // 形状自检：这条作业的**输入确实读不出来**了。判据与 `claim_media_processing_work` 里那句读
    // 逐字同形（同样的三处 INNER JOIN），刻意重写一遍——用例要能独立发现生产那边换了口径。
    // 少了这条断言，后面那个「退休」可能因为别的原因变绿。
    let readable: i64 = sqlx::query_scalar(
        "SELECT count(*) FROM linggan_media_processing_job job \
         JOIN linggan_media_blob blob ON blob.sha256=job.blob_sha256 \
         JOIN linggan_media_slot slot ON slot.slot_key=job.slot_key \
         JOIN linggan_material_content content \
           ON content.platform=slot.platform AND content.content_external_id=slot.content_external_id \
         WHERE job.job_ref=$1",
    )
    .bind(missing_job)
    .fetch_one(database.pool())
    .await
    .expect("输入可读性是能查的");
    assert_eq!(
        readable, 0,
        "这条作业的输入必须真的读不出来，否则用例测的不是目标形状"
    );

    // 排队顺序：素材不在的那条排在前面（生产里正是它堵在队首）。
    sqlx::query(
        "UPDATE linggan_media_processing_work SET next_attempt_at=scope_001_now()-interval '1 hour' \
         WHERE job_ref=$1",
    )
    .bind(missing_job)
    .execute(database.pool())
    .await
    .expect("排队时间是可变控制状态");

    let outcome = claim_media_processing_work(&database, Uuid::new_v4(), &kinds(&["asr"]))
        .await
        .expect("读不出输入的作业不是错误，是一次正常结局");
    match outcome {
        MediaProcessingClaimOutcome::Retired {
            job_ref,
            processor_kind,
            reason,
        } => {
            assert_eq!(job_ref, missing_job, "退休的必须是队首那条");
            assert_eq!(processor_kind, "asr");
            assert_eq!(reason, "source_material_missing");
        }
        other => panic!("素材不在的作业应当当场退休，而不是 {other:?}"),
    }

    // 三处留痕：控制行、理由、事件。没有尝试过，就不许把 attempt_count 写成 3（表的 CHECK 也这么要求）。
    let work = sqlx::query(
        "SELECT state,last_error,attempt_count,claim_generation,completed_at IS NOT NULL AS closed \
         FROM linggan_media_processing_work WHERE job_ref=$1",
    )
    .bind(missing_job)
    .fetch_one(database.pool())
    .await
    .expect("the work row is readable");
    assert_eq!(work.get::<String, _>("state"), "not_applicable");
    assert_eq!(
        work.get::<Option<String>, _>("last_error").as_deref(),
        Some("source_material_missing")
    );
    assert_eq!(work.get::<i32, _>("attempt_count"), 0, "一次都没试过");
    assert_eq!(work.get::<i32, _>("claim_generation"), 0, "没有发出过租约");
    assert!(work.get::<bool, _>("closed"), "退休必须记下结束时刻");
    assert_eq!(
        event_rows(&database, missing_job).await,
        vec![
            ("pending".to_owned(), Some(REQUEUE_REASON.to_owned())),
            (
                "invalidated".to_owned(),
                Some("source_material_missing".to_owned())
            ),
        ],
        "事件流里要留下退休的理由，而不是安静地消失"
    );

    // 关键的一半：后面那条**没有**被连坐。
    let healthy_state: String =
        sqlx::query_scalar("SELECT state FROM linggan_media_processing_work WHERE job_ref=$1")
            .bind(healthy_job)
            .fetch_one(database.pool())
            .await
            .expect("the healthy work row is readable");
    assert_eq!(healthy_state, "pending", "退休只退它自己那条");

    let claim = match claim_media_processing_work(&database, Uuid::new_v4(), &kinds(&["asr"]))
        .await
        .expect("the claim is readable")
    {
        MediaProcessingClaimOutcome::Claimed(claim) => claim,
        other => panic!("队首退休之后，下一条应当照常领得到：{other:?}"),
    };
    assert_eq!(claim.job_ref, healthy_job);
    assert_eq!(claim.blob_sha256, healthy_sha);
}

/// 预演是「真的做一遍再撤回」：报的条数与真做一致，库里一条不留。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn dry_run_reports_what_a_real_run_would_do_and_leaves_nothing_behind() {
    let database = proof_database("media_requeue_dry_run").await;
    let (sha256, slot_key) = seed_media_without_jobs(&database, 1, "video").await;
    insert_outdated_job(&database, &sha256, &slot_key, "asr", BASELINE).await;

    let preview = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), true)
        .await
        .expect("a dry run is readable");
    assert_eq!(preview[0].enqueued_jobs, 1);
    assert_eq!(jobs_of(&database, "asr", ASR_CURRENT).await.len(), 0);

    let real = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), false)
        .await
        .expect("the named kind is registered");
    assert_eq!(real[0].enqueued_jobs, preview[0].enqueued_jobs);
    assert_eq!(jobs_of(&database, "asr", ASR_CURRENT).await.len(), 1);
}

/// 名字打错必须当场报错。安静地排 0 条会被读成「这一类没有旧作业」——正是本次重排要消灭的
/// 失败形态（196 条 asr 里 195 条静默失败就是这么藏了三天）。顺带钉住版本表本身。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn requeue_refuses_a_kind_that_has_no_registered_version() {
    let database = proof_database("media_requeue_unregistered").await;

    assert_eq!(processor_version_for_kind("image_ocr"), Some(CURRENT));
    // Video frame text was retired on 2026-11-16; its historical jobs keep their version.
    assert_eq!(processor_version_for_kind("video_frame_ocr"), None);
    assert_eq!(processor_version_for_kind("asr"), Some(ASR_CURRENT));
    assert_eq!(processor_version_for_kind("thumbnail"), Some(BASELINE));
    assert_eq!(processor_version_for_kind("audio_extract"), Some(BASELINE));
    assert_eq!(processor_version_for_kind("image_ocr_v2"), None);

    let error = requeue_outdated_processor_jobs(&database, &kinds(&["image_ocr_ocr"]), true)
        .await
        .expect_err("an unregistered processor kind is refused");
    assert!(
        error.to_string().contains("image_ocr_ocr"),
        "报错要点出是哪个名字：{error}"
    );
}

#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn normal_claim_skips_all_legacy_image_ocr_versions() {
    let database = proof_database("ocr_supported_versions").await;
    let (sha, slot) = seed_media_without_jobs(&database, 82, "image").await;
    for version in [
        "local-v3",
        CURRENT,
        linggan_evidence::ocr_adoption_persistence::PROCESSOR_VERSION,
    ] {
        insert_outdated_job(&database, &sha, &slot, "image_ocr", version).await;
    }
    ensure_media_processing_work(&database).await.unwrap();
    assert!(matches!(
        claim_media_processing_work(&database, Uuid::new_v4(), &kinds(&["image_ocr"]))
            .await
            .unwrap(),
        MediaProcessingClaimOutcome::Idle
    ));
}

// ---------------------------------------------------------------------------------------------
// 2026-11-30：永远领不到的 work 行的收口，与按终局失败原因重排。
//
// 词表在用例里刻意重写一遍，不从生产代码导出：改理由词是一次需要想清楚读路径的改动。
const SUPERSEDED: &str = "superseded_by_processor_version";
const LIVE_PHOTO_MOTION: &str = "live_photo_motion_not_applicable";
const ASR_OUTPUT_MISSING: &str = "asr_output_missing";
const FAILURE_REQUEUE_REASON: &str = "requeued_after_terminal_failure:asr_output_missing";
const ASR_STALE: &str = "local-v2";

/// 把一条作业的可变控制行摆成生产库里的样子。`terminal` 被表约束钉死为试满 3 次，
/// `completed`／`not_applicable` 必须带 `completed_at`，`leased` 必须带租约。
async fn set_work(
    database: &Database,
    job_ref: Uuid,
    state: &str,
    attempt_count: i32,
    last_error: Option<&str>,
) {
    let updated = sqlx::query(
        "UPDATE linggan_media_processing_work SET state=$2,attempt_count=$3,last_error=$4, \
           completed_at=CASE WHEN $2 IN ('completed','not_applicable') THEN scope_001_now() END, \
           worker_instance_ref=CASE WHEN $2='leased' THEN gen_random_uuid() END, \
           lease_expires_at=CASE WHEN $2='leased' THEN scope_001_now()+interval '1 hour' END, \
           claim_generation=$3,updated_at=scope_001_now() \
         WHERE job_ref=$1",
    )
    .bind(job_ref)
    .bind(state)
    .bind(attempt_count)
    .bind(last_error)
    .execute(database.pool())
    .await
    .expect("the mutable control row accepts the production shape");
    assert_eq!(updated.rows_affected(), 1, "the job has a work row");
}

#[derive(Debug, PartialEq)]
struct WorkRow {
    state: String,
    last_error: Option<String>,
    attempt_count: i32,
    closed: bool,
}

async fn work_of(database: &Database, job_ref: Uuid) -> WorkRow {
    let row = sqlx::query(
        "SELECT state,last_error,attempt_count,completed_at IS NOT NULL AS closed \
         FROM linggan_media_processing_work WHERE job_ref=$1",
    )
    .bind(job_ref)
    .fetch_one(database.pool())
    .await
    .expect("the work row is readable");
    WorkRow {
        state: row.get("state"),
        last_error: row.get("last_error"),
        attempt_count: row.get("attempt_count"),
        closed: row.get("closed"),
    }
}

fn work(state: &str, last_error: Option<&str>, attempt_count: i32, closed: bool) -> WorkRow {
    WorkRow {
        state: state.to_owned(),
        last_error: last_error.map(str::to_owned),
        attempt_count,
        closed,
    }
}

async fn current_asr_jobs_on(database: &Database, slot_key: &str) -> Vec<Uuid> {
    sqlx::query_scalar(
        "SELECT job_ref FROM linggan_media_processing_job \
         WHERE processor_kind='asr' AND processor_version=$1 AND slot_key=$2",
    )
    .bind(ASR_CURRENT)
    .bind(slot_key)
    .fetch_all(database.pool())
    .await
    .expect("jobs are readable")
}

/// 版本升级之后，旧版本的 `pending`／`retry_wait` 永远领不到（认领只领当前版本）。
/// 2026-11-30 生产：asr `local-v2` 待处理 220、待重试 80，其中 100 条已有完成的 `local-v3`。
///
/// 钉住四件事：已有当前版本的旧行被收口（不论当前版本是本次补出来的还是早就有）；收口保留尝试
/// 次数与事件史、不写成 `terminal`；在途租约与已终局的行不碰；预演与真做报同一组数，且幂等。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn requeue_closes_outdated_work_once_a_current_version_exists() {
    let database = proof_database("media_requeue_supersede").await;
    // 键 1：旧版待处理 + 早已完成的当前版本。
    let (sha1, slot1) = seed_media_without_jobs(&database, 101, "video").await;
    let stale_pending = insert_outdated_job(&database, &sha1, &slot1, "asr", ASR_STALE).await;
    let done_current = insert_outdated_job(&database, &sha1, &slot1, "asr", ASR_CURRENT).await;
    // 键 2：旧版待重试（试过一次），还没有当前版本。
    let (sha2, slot2) = seed_media_without_jobs(&database, 102, "video").await;
    let stale_retry = insert_outdated_job(&database, &sha2, &slot2, "asr", ASR_STALE).await;
    // 键 3：旧版正在租约中——可能仍在执行，不许碰。
    let (sha3, slot3) = seed_media_without_jobs(&database, 103, "video").await;
    let stale_leased = insert_outdated_job(&database, &sha3, &slot3, "asr", ASR_STALE).await;
    // 键 4：旧版已终局——它是一个结局，不是积压。
    let (sha4, slot4) = seed_media_without_jobs(&database, 104, "video").await;
    let stale_terminal = insert_outdated_job(&database, &sha4, &slot4, "asr", BASELINE).await;
    ensure_media_processing_work(&database).await.unwrap();
    set_work(&database, done_current, "completed", 1, None).await;
    set_work(
        &database,
        stale_retry,
        "retry_wait",
        1,
        Some("process_timeout"),
    )
    .await;
    set_work(&database, stale_leased, "leased", 1, None).await;
    set_work(
        &database,
        stale_terminal,
        "terminal",
        3,
        Some(ASR_OUTPUT_MISSING),
    )
    .await;

    let preview = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), true)
        .await
        .expect("a dry run is readable");
    assert_eq!(
        (
            preview[0].enqueued_jobs,
            preview[0].superseded_works,
            preview[0].live_photo_motion_works,
            preview[0].remaining_outdated_backlog
        ),
        (3, 2, 0, 0),
        "键 2/3/4 各补一条当前版本；键 1、2 的旧行收口；在途的那条不算积压也不收口"
    );
    assert_eq!(
        work_of(&database, stale_pending).await.state,
        "pending",
        "预演一行不留"
    );
    assert!(current_asr_jobs_on(&database, &slot2).await.is_empty());

    let real = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), false)
        .await
        .expect("the named kind is registered");
    assert_eq!(
        (
            real[0].enqueued_jobs,
            real[0].superseded_works,
            real[0].live_photo_motion_works,
            real[0].remaining_outdated_backlog
        ),
        (3, 2, 0, 0),
        "真做与预演报同一组数"
    );
    assert_eq!(
        work_of(&database, stale_pending).await,
        work("not_applicable", Some(SUPERSEDED), 0, true)
    );
    assert_eq!(
        work_of(&database, stale_retry).await,
        work("not_applicable", Some(SUPERSEDED), 1, true),
        "试过一次就是一次：不伪造成试满，也不抹掉"
    );
    assert_eq!(work_of(&database, stale_leased).await.state, "leased");
    assert_eq!(
        work_of(&database, stale_terminal).await,
        work("terminal", Some(ASR_OUTPUT_MISSING), 3, false)
    );
    assert_eq!(
        event_rows(&database, stale_pending).await,
        vec![("cancelled".to_owned(), Some(SUPERSEDED.to_owned()))],
        "收口在事件流里留痕"
    );
    // 作业本身原样留着：收口只动控制行。
    assert_eq!(job_row(&database, stale_pending).await.2, ASR_STALE);
    assert_eq!(work_of(&database, done_current).await.state, "completed");

    let again = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), false)
        .await
        .expect("a second run is not an error");
    assert_eq!(
        (again[0].enqueued_jobs, again[0].superseded_works),
        (0, 0),
        "幂等"
    );
    // 收口的行不会被投影重新变回可领的活；补排出来的当前版本照常投影成待领的 work。
    // （这里不直接认领：键 3 那条在途租约占着 asr 唯一的并发车道，认领闸如实返回 Idle。）
    ensure_media_processing_work(&database).await.unwrap();
    assert_eq!(
        work_of(&database, stale_pending).await.state,
        "not_applicable"
    );
    for slot in [&slot2, &slot3, &slot4] {
        let jobs = current_asr_jobs_on(&database, slot).await;
        assert_eq!(jobs.len(), 1, "{slot} 有一条当前版本");
        assert_eq!(work_of(&database, jobs[0]).await.state, "pending");
    }
}

/// 实况动态组件不再处理（2026-11-04 Mog 决定）。规则生效前留下的 `pending` 认领与重排都排除，
/// 永远不会被领走：收口成 `not_applicable`，任何版本都一样，并且不补排当前版本。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn requeue_closes_live_photo_motion_work_that_can_never_be_claimed() {
    let database = proof_database("media_requeue_live_photo_motion").await;
    let content_id = "requeue-live-photo";
    let slot_key = format!("xhs:{content_id}:live_photo:1");
    let motion = "https://media.example/requeue-live-motion.mp4";
    let still = "https://media.example/requeue-live-still.webp";
    submit_package(
        &database,
        "media_slots",
        serde_json::json!({"contentExternalId":content_id}),
        serde_json::json!({
            "kind":"media_slot","slotKey":slot_key,"observationRef":Uuid::new_v4(),
            "slot":{"role":"live_photo","ordinal":1},
            "observation":{
                "externalUri":motion,"candidateUris":[motion,still],
                "components":{"still":{"candidateUris":[still]},"motion":{"candidateUris":[motion]}},
                "observedAt":"2026-08-28T10:00:00Z"
            },
            "sourceObject":{"platform":"xhs","type":"content","externalId":content_id}
        }),
    )
    .await;
    // 现行准入拒收动态组件的字节；这里还原的是规则生效前已经落库的那份。
    let motion_sha = format!("{:064x}", 105);
    sqlx::query(
        "INSERT INTO linggan_media_blob(sha256,mime_type,byte_size,storage_key) \
         VALUES($1,'video/mp4',12,$2)",
    )
    .bind(&motion_sha)
    .bind(format!("blobs/{}/{}", &motion_sha[..2], motion_sha))
    .execute(database.pool())
    .await
    .expect("the historical motion blob row is insertable");
    let stale = insert_outdated_job(&database, &motion_sha, &slot_key, "asr", ASR_STALE).await;
    let current = insert_outdated_job(&database, &motion_sha, &slot_key, "asr", ASR_CURRENT).await;
    // 投影已经不给动态组件建 work 行（规则生效后），生产里的行是规则生效前留下的。
    for job_ref in [stale, current] {
        sqlx::query(
            "INSERT INTO linggan_media_processing_work(work_ref,job_ref) VALUES(gen_random_uuid(),$1)",
        )
        .bind(job_ref)
        .execute(database.pool())
        .await
        .expect("a pre-rule work row is insertable");
    }
    set_work(&database, current, "retry_wait", 2, Some("process_timeout")).await;

    let summary = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), false)
        .await
        .expect("the named kind is registered");
    assert_eq!(
        (
            summary[0].enqueued_jobs,
            summary[0].live_photo_motion_works,
            summary[0].superseded_works,
            summary[0].remaining_outdated_backlog
        ),
        (0, 2, 0, 0),
        "动态组件不补排；两条（旧版与当前版）都收口，且归在实况理由下"
    );
    assert_eq!(
        work_of(&database, stale).await,
        work("not_applicable", Some(LIVE_PHOTO_MOTION), 0, true)
    );
    assert_eq!(
        work_of(&database, current).await,
        work("not_applicable", Some(LIVE_PHOTO_MOTION), 2, true)
    );
    assert_eq!(
        event_rows(&database, current).await,
        vec![("cancelled".to_owned(), Some(LIVE_PHOTO_MOTION.to_owned()))]
    );
}

/// 按终局失败原因重排：只给「每一次结局都是 `asr_output_missing`、且还没有当前版本」的键补排。
/// 2026-11-30 生产：320 条（v1 195、v2 125），成因是 9 月 launchd PATH 缺 ffmpeg，已随 v3 修复。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn terminal_failure_requeue_covers_only_keys_whose_every_outcome_is_that_failure() {
    let database = proof_database("media_requeue_terminal_failure").await;
    // A：唯一结局是 asr_output_missing → 补排。
    let (sha_a, slot_a) = seed_media_without_jobs(&database, 111, "video").await;
    let a_v1 = insert_outdated_job(&database, &sha_a, &slot_a, "asr", BASELINE).await;
    // B：同样的失败，外加一条领不到的旧版待处理 → 补排，旧版待处理在同一事务里收口。
    let (sha_b, slot_b) = seed_media_without_jobs(&database, 112, "video").await;
    let b_v1 = insert_outdated_job(&database, &sha_b, &slot_b, "asr", BASELINE).await;
    let b_v2 = insert_outdated_job(&database, &sha_b, &slot_b, "asr", ASR_STALE).await;
    // C：后来 v2 跑成功了 → 不碰。
    let (sha_c, slot_c) = seed_media_without_jobs(&database, 113, "video").await;
    let c_v1 = insert_outdated_job(&database, &sha_c, &slot_c, "asr", BASELINE).await;
    let c_v2 = insert_outdated_job(&database, &sha_c, &slot_c, "asr", ASR_STALE).await;
    // D：别的失败 → 不碰。
    let (sha_d, slot_d) = seed_media_without_jobs(&database, 114, "video").await;
    let d_v1 = insert_outdated_job(&database, &sha_d, &slot_d, "asr", BASELINE).await;
    // E：已经有当前版本 → 结局由那一条说了算，不碰。
    let (sha_e, slot_e) = seed_media_without_jobs(&database, 115, "video").await;
    let e_v1 = insert_outdated_job(&database, &sha_e, &slot_e, "asr", BASELINE).await;
    insert_outdated_job(&database, &sha_e, &slot_e, "asr", ASR_CURRENT).await;
    // F：另一条因素材不在库里而被退休 → 重排只会再退休一次，不碰。
    let (sha_f, slot_f) = seed_media_without_jobs(&database, 116, "video").await;
    let f_v1 = insert_outdated_job(&database, &sha_f, &slot_f, "asr", BASELINE).await;
    let f_v2 = insert_outdated_job(&database, &sha_f, &slot_f, "asr", ASR_STALE).await;
    ensure_media_processing_work(&database).await.unwrap();
    for job_ref in [a_v1, b_v1, c_v1, e_v1, f_v1] {
        set_work(&database, job_ref, "terminal", 3, Some(ASR_OUTPUT_MISSING)).await;
    }
    set_work(&database, c_v2, "completed", 1, None).await;
    set_work(&database, d_v1, "terminal", 3, Some("process_timeout")).await;
    set_work(
        &database,
        f_v2,
        "not_applicable",
        0,
        Some("source_material_missing"),
    )
    .await;

    let preview = requeue_terminal_failure_jobs(&database, "asr", ASR_OUTPUT_MISSING, true)
        .await
        .expect("a dry run is readable");
    assert_eq!((preview.enqueued_jobs, preview.superseded_works), (2, 1));
    assert!(
        current_asr_jobs_on(&database, &slot_a).await.is_empty(),
        "预演一行不留"
    );
    assert_eq!(work_of(&database, b_v2).await.state, "pending");

    let real = requeue_terminal_failure_jobs(&database, "asr", ASR_OUTPUT_MISSING, false)
        .await
        .expect("the failure is registered as requeueable");
    assert_eq!(
        (
            real.target_version.as_str(),
            real.enqueued_jobs,
            real.superseded_works
        ),
        (ASR_CURRENT, 2, 1)
    );
    for slot in [&slot_a, &slot_b] {
        let jobs = current_asr_jobs_on(&database, slot).await;
        assert_eq!(jobs.len(), 1, "{slot} 补排一条当前版本");
        assert_eq!(
            event_rows(&database, jobs[0]).await,
            vec![(
                "pending".to_owned(),
                Some(FAILURE_REQUEUE_REASON.to_owned())
            )],
            "补排理由与版本升级重排分开记"
        );
    }
    for slot in [&slot_c, &slot_d, &slot_f] {
        assert!(
            current_asr_jobs_on(&database, slot).await.is_empty(),
            "{slot} 不在范围内"
        );
    }
    assert_eq!(current_asr_jobs_on(&database, &slot_e).await.len(), 1);
    assert_eq!(
        work_of(&database, b_v2).await,
        work("not_applicable", Some(SUPERSEDED), 0, true)
    );
    // 旧的失败原样留着：重排是追加，不改写已经发生过的结局。
    assert_eq!(
        work_of(&database, a_v1).await,
        work("terminal", Some(ASR_OUTPUT_MISSING), 3, false)
    );

    // 补出来的作业沿既有投影成为可领的活。
    ensure_media_processing_work(&database).await.unwrap();
    for slot in [&slot_a, &slot_b] {
        let job = current_asr_jobs_on(&database, slot).await[0];
        assert_eq!(work_of(&database, job).await.state, "pending");
    }

    let again = requeue_terminal_failure_jobs(&database, "asr", ASR_OUTPUT_MISSING, false)
        .await
        .expect("a second run is not an error");
    assert_eq!(
        (again.enqueued_jobs, again.superseded_works),
        (0, 0),
        "幂等"
    );
}

/// 只有登记过「成因已修复」的失败才能按原因重排；别的失败重排只会再失败一次。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn terminal_failure_requeue_refuses_unregistered_failures() {
    let database = proof_database("media_requeue_terminal_failure_refused").await;
    for (kind, failure) in [
        ("asr", "process_timeout"),
        ("audio_extract", ASR_OUTPUT_MISSING),
        ("image_ocr", ASR_OUTPUT_MISSING),
    ] {
        let error = requeue_terminal_failure_jobs(&database, kind, failure, true)
            .await
            .expect_err("an unregistered failure is refused");
        assert!(
            matches!(
                &error,
                ProducerRuntimeError::TerminalFailureNotRequeueable { processor_kind, failure: named }
                    if processor_kind == kind && named == failure
            ),
            "{kind}/{failure}: {error}"
        );
    }
}

/// 旧二进制对着新库跑重排：库里已有它不认识（或比它当前版本更新）的版本时，整次拒绝、一行不写。
///
/// 用例里无法换掉编译进来的当前版本，所以反过来造：库里出现一个比本二进制当前版本（`local-v3`）
/// 更新的 `local-v4`，与「编译目标是 `local-v2` 的旧二进制面对含 `local-v3` 的库」是同一个形状。
/// 若不拒绝，旧版本的待领行会被补排，而真正最新的 `local-v4` 待领行会被当成「被取代」关掉。
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn requeue_refuses_when_the_database_holds_a_version_newer_than_this_binary() {
    let database = proof_database("media_requeue_newer_version_present").await;
    let (sha1, slot1) = seed_media_without_jobs(&database, 121, "video").await;
    let newer = insert_outdated_job(&database, &sha1, &slot1, "asr", "local-v4").await;
    let older_on_same_key = insert_outdated_job(&database, &sha1, &slot1, "asr", ASR_CURRENT).await;
    let (sha2, slot2) = seed_media_without_jobs(&database, 122, "video").await;
    let failed = insert_outdated_job(&database, &sha2, &slot2, "asr", BASELINE).await;
    ensure_media_processing_work(&database).await.unwrap();
    set_work(&database, failed, "terminal", 3, Some(ASR_OUTPUT_MISSING)).await;
    let jobs_before: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_media_processing_job")
        .fetch_one(database.pool())
        .await
        .unwrap();

    for dry_run in [true, false] {
        let error = requeue_outdated_processor_jobs(&database, &kinds(&["asr"]), dry_run)
            .await
            .expect_err("an unknown newer version makes the whole requeue refuse");
        assert!(
            matches!(
                &error,
                ProducerRuntimeError::ProcessorVersionNotOlder { processor_kind, version, target_version }
                    if processor_kind == "asr" && version == "local-v4" && target_version == ASR_CURRENT
            ),
            "{error}"
        );
        let error = requeue_terminal_failure_jobs(&database, "asr", ASR_OUTPUT_MISSING, dry_run)
            .await
            .expect_err("the failure requeue refuses for the same reason");
        assert!(
            matches!(error, ProducerRuntimeError::ProcessorVersionNotOlder { .. }),
            "{error}"
        );
    }
    let jobs_after: i64 = sqlx::query_scalar("SELECT count(*) FROM linggan_media_processing_job")
        .fetch_one(database.pool())
        .await
        .unwrap();
    assert_eq!(jobs_after, jobs_before, "一条作业都没补");
    assert_eq!(
        work_of(&database, newer).await.state,
        "pending",
        "最新版本不被收口"
    );
    assert_eq!(work_of(&database, older_on_same_key).await.state, "pending");
    assert!(event_rows(&database, newer).await.is_empty());
}

/// 一次点名多类时先核对全部，再写任何一类：第二类的版本核对不通过，第一类也一条不写。
/// （逐类事务下，若只在各自事务里核对，第一类在第二类被拒绝前就已经提交了。）
#[tokio::test]
#[ignore = "requires the isolated PostgreSQL 16 proof harness"]
async fn requeue_checks_every_named_kind_before_writing_any() {
    let database = proof_database("media_requeue_check_all_first").await;
    let (sha1, slot1) = seed_media_without_jobs(&database, 131, "video").await;
    let stale = insert_outdated_job(&database, &sha1, &slot1, "asr", ASR_STALE).await;
    // 第二类里出现一个本二进制不认识的版本。
    let (sha2, slot2) = seed_media_without_jobs(&database, 132, "video").await;
    insert_outdated_job(&database, &sha2, &slot2, "thumbnail", "local-v2").await;
    ensure_media_processing_work(&database).await.unwrap();

    let error = requeue_outdated_processor_jobs(&database, &kinds(&["asr", "thumbnail"]), false)
        .await
        .expect_err("the unknown thumbnail version refuses the whole run");
    assert!(
        matches!(
            &error,
            ProducerRuntimeError::ProcessorVersionNotOlder { processor_kind, version, .. }
                if processor_kind == "thumbnail" && version == "local-v2"
        ),
        "{error}"
    );
    assert!(
        current_asr_jobs_on(&database, &slot1).await.is_empty(),
        "第一类没有被提交"
    );
    assert_eq!(work_of(&database, stale).await.state, "pending");
}
