use super::*;

#[derive(Clone)]
pub(super) struct LocalWebState {
    pub(super) database: LocalDatabaseState,
    pub(super) active_media_sessions: Arc<tokio::sync::Mutex<BTreeSet<uuid::Uuid>>>,
    pub(super) account_digest_key: Option<Arc<Vec<u8>>>,
}

#[derive(Clone)]
pub(super) enum LocalDatabaseState {
    NotConfigured,
    DatabaseUnavailable,
    /// 连得上，但本地读取面的基础 schema 不在，所以这个进程读不了任何东西。连接留着：
    /// `/health` 的就绪判定要拿它问清楚**为什么**不在（台账有没有、缺哪个迁移），
    /// 而不是在这里替它猜一个原因。
    SchemaUnavailable(Arc<Database>),
    Ready(Arc<Database>),
}

impl LocalDatabaseState {
    pub(super) fn database(&self) -> Option<&Database> {
        match self {
            Self::Ready(database) => Some(database),
            Self::NotConfigured | Self::DatabaseUnavailable | Self::SchemaUnavailable(_) => None,
        }
    }

    pub(super) async fn health_state(
        &self,
    ) -> (&'static str, &'static str, &'static str, &'static str) {
        match self {
            Self::NotConfigured => (
                "SOURCE_INCOMPLETE",
                "NOT_CONNECTED",
                "NOT_CONFIGURED",
                "NOT_CHECKED",
            ),
            Self::DatabaseUnavailable => (
                "SOURCE_INCOMPLETE",
                "NOT_CONNECTED",
                "CONFIGURED_UNAVAILABLE",
                "LOCAL_001_DATABASE_UNAVAILABLE",
            ),
            Self::SchemaUnavailable(_) => (
                "SOURCE_INCOMPLETE",
                "NOT_CONNECTED",
                "CONFIGURED_UNAVAILABLE",
                "LOCAL_001_SCHEMA_UNAVAILABLE",
            ),
            Self::Ready(database) => match local_discovery_schema_is_ready(database).await {
                Ok(true) => match producer_runtime_schema_is_ready(database).await {
                    Ok(true) => (
                        FULL_PRODUCER_RUNTIME_DATA_STATE,
                        "MANUAL_RUNTIME_PACKAGES",
                        "READY",
                        FULL_PRODUCER_RUNTIME_SCHEMA,
                    ),
                    Ok(false) => match local_producer_schema_is_ready(database).await {
                        Ok(true) => (
                            "LOCAL_TRUSTED_PRODUCER",
                            "MANUAL_DISCOVERY_ONLY",
                            "READY",
                            "LOCAL_003_SCHEMA_READY",
                        ),
                        Ok(false) => (
                            "LOCAL_DISCOVERY_READ_PROJECTION",
                            "DISCOVERY_ONLY",
                            "READY",
                            "LOCAL_001_SCHEMA_READY",
                        ),
                        Err(_) => (
                            "SOURCE_INCOMPLETE",
                            "NOT_CONNECTED",
                            "CONFIGURED_UNAVAILABLE",
                            "LOCAL_003_DATABASE_UNAVAILABLE",
                        ),
                    },
                    Err(_) => (
                        "SOURCE_INCOMPLETE",
                        "NOT_CONNECTED",
                        "CONFIGURED_UNAVAILABLE",
                        "PLUGIN_RUNTIME_001_DATABASE_UNAVAILABLE",
                    ),
                },
                Ok(false) => (
                    "SOURCE_INCOMPLETE",
                    "NOT_CONNECTED",
                    "CONFIGURED_UNAVAILABLE",
                    "LOCAL_001_SCHEMA_UNAVAILABLE",
                ),
                Err(_) => (
                    "SOURCE_INCOMPLETE",
                    "NOT_CONNECTED",
                    "CONFIGURED_UNAVAILABLE",
                    "LOCAL_001_DATABASE_UNAVAILABLE",
                ),
            },
        }
    }
}

impl LocalWebState {
    pub(super) fn new(
        database: LocalDatabaseState,
        account_digest_key: Option<Arc<Vec<u8>>>,
    ) -> Self {
        Self {
            database,
            active_media_sessions: Default::default(),
            account_digest_key,
        }
    }
}

pub(super) fn configured_account_digest_key() -> Option<Arc<Vec<u8>>> {
    let value = std::env::var("LINGGAN_ACCOUNT_DIGEST_KEY").ok()?;
    let bytes = value.into_bytes();
    (bytes.len() >= 32).then(|| Arc::new(bytes))
}

pub(super) async fn configured_database_state() -> LocalDatabaseState {
    let Ok(url) = std::env::var("LINGGAN_LOCAL_DATABASE_URL") else {
        return LocalDatabaseState::NotConfigured;
    };
    let database = match Database::connect(&url).await {
        Ok(database) => database,
        Err(_) => return LocalDatabaseState::DatabaseUnavailable,
    };
    classify_database(database).await
}

/// 连上之后的分类：这个进程的本地读取面能不能用。不能用的原因不在这里猜——连接留着，
/// `/health` 的就绪判定会拿它问出确切原因。
pub(super) async fn classify_database(database: Database) -> LocalDatabaseState {
    if local_discovery_schema_is_ready(&database)
        .await
        .unwrap_or(false)
    {
        LocalDatabaseState::Ready(Arc::new(database))
    } else {
        LocalDatabaseState::SchemaUnavailable(Arc::new(database))
    }
}
