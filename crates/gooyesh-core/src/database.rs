//! Local SQLite repository for job history and non-sensitive preferences.
//!
//! Credentials and API keys must be stored through the platform credential store,
//! never in this database.

use std::path::Path;
use rusqlite::{params, Connection, OptionalExtension};
use thiserror::Error;

use crate::{AudioSource, EngineKind};

const SCHEMA_VERSION: i64 = 1;

#[derive(Debug, Error)]
pub enum DatabaseError {
    #[error("database error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("database schema version {found} is newer than supported version {supported}")]
    NewerSchema { found: i64, supported: i64 },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JobState {
    Queued,
    Running,
    Completed,
    Failed,
    Cancelled,
}

impl JobState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
            Self::Cancelled => "cancelled",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewJob<'a> {
    pub id: &'a str,
    pub source: AudioSource,
    pub engine: EngineKind,
    pub created_at_ms: i64,
    pub source_name: Option<&'a str>,
    pub output_path: Option<&'a str>,
    pub model_fingerprint: Option<&'a str>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct JobRecord {
    pub id: String,
    pub source: String,
    pub engine: String,
    pub state: String,
    pub created_at_ms: i64,
    pub updated_at_ms: i64,
    pub source_name: Option<String>,
    pub output_path: Option<String>,
    pub model_fingerprint: Option<String>,
    pub error_message: Option<String>,
}

pub struct Database {
    connection: Connection,
}

impl Database {
    pub fn open(path: impl AsRef<Path>) -> Result<Self, DatabaseError> {
        let mut connection = Connection::open(path)?;
        connection.execute_batch("PRAGMA foreign_keys = ON; PRAGMA journal_mode = WAL;")?;
        Self::migrate(&mut connection)?;
        Ok(Self { connection })
    }

    pub fn in_memory() -> Result<Self, DatabaseError> {
        let mut connection = Connection::open_in_memory()?;
        connection.execute_batch("PRAGMA foreign_keys = ON;")?;
        Self::migrate(&mut connection)?;
        Ok(Self { connection })
    }

    fn migrate(connection: &mut Connection) -> Result<(), DatabaseError> {
        let version: i64 =
            connection.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > SCHEMA_VERSION {
            return Err(DatabaseError::NewerSchema {
                found: version,
                supported: SCHEMA_VERSION,
            });
        }
        if version == 0 {
            let transaction = connection.transaction()?;
            transaction.execute_batch(
                "CREATE TABLE jobs (
                    id TEXT PRIMARY KEY NOT NULL,
                    source TEXT NOT NULL CHECK(source IN ('push_to_talk', 'file')),
                    engine TEXT NOT NULL CHECK(engine IN ('tiny_asr', 'gemini')),
                    state TEXT NOT NULL CHECK(state IN ('queued', 'running', 'completed', 'failed', 'cancelled')),
                    created_at_ms INTEGER NOT NULL,
                    updated_at_ms INTEGER NOT NULL,
                    source_name TEXT,
                    output_path TEXT,
                    model_fingerprint TEXT,
                    error_message TEXT
                );
                CREATE INDEX jobs_created_at_idx ON jobs(created_at_ms DESC);

                CREATE TABLE chunks (
                    id TEXT PRIMARY KEY NOT NULL,
                    job_id TEXT NOT NULL REFERENCES jobs(id) ON DELETE CASCADE,
                    ordinal INTEGER NOT NULL,
                    start_ms INTEGER NOT NULL,
                    end_ms INTEGER NOT NULL,
                    state TEXT NOT NULL CHECK(state IN ('queued', 'running', 'completed', 'failed')),
                    transcript TEXT,
                    UNIQUE(job_id, ordinal)
                );

                CREATE TABLE preferences (
                    key TEXT PRIMARY KEY NOT NULL,
                    value TEXT NOT NULL,
                    updated_at_ms INTEGER NOT NULL
                );

                PRAGMA user_version = 1;",
            )?;
            transaction.commit()?;
        }
        Ok(())
    }

    pub fn create_job(&self, job: NewJob<'_>) -> Result<(), DatabaseError> {
        self.connection.execute(
            "INSERT INTO jobs
             (id, source, engine, state, created_at_ms, updated_at_ms, source_name, output_path, model_fingerprint)
             VALUES (?1, ?2, ?3, 'queued', ?4, ?4, ?5, ?6, ?7)",
            params![
                job.id,
                job.source.as_str(),
                job.engine.as_str(),
                job.created_at_ms,
                job.source_name,
                job.output_path,
                job.model_fingerprint
            ],
        )?;
        Ok(())
    }

    pub fn set_job_state(
        &self,
        id: &str,
        state: JobState,
        updated_at_ms: i64,
        error_message: Option<&str>,
    ) -> Result<bool, DatabaseError> {
        let changed = self.connection.execute(
            "UPDATE jobs SET state = ?2, updated_at_ms = ?3, error_message = ?4 WHERE id = ?1",
            params![id, state.as_str(), updated_at_ms, error_message],
        )?;
        Ok(changed == 1)
    }

    pub fn get_job(&self, id: &str) -> Result<Option<JobRecord>, DatabaseError> {
        self.connection
            .query_row(
                "SELECT id, source, engine, state, created_at_ms, updated_at_ms,
                        source_name, output_path, model_fingerprint, error_message
                 FROM jobs WHERE id = ?1",
                [id],
                |row| {
                    Ok(JobRecord {
                        id: row.get(0)?,
                        source: row.get(1)?,
                        engine: row.get(2)?,
                        state: row.get(3)?,
                        created_at_ms: row.get(4)?,
                        updated_at_ms: row.get(5)?,
                        source_name: row.get(6)?,
                        output_path: row.get(7)?,
                        model_fingerprint: row.get(8)?,
                        error_message: row.get(9)?,
                    })
                },
            )
            .optional()
            .map_err(DatabaseError::from)
    }

    pub fn set_preference(
        &self,
        key: &str,
        value: &str,
        updated_at_ms: i64,
    ) -> Result<(), DatabaseError> {
        self.connection.execute(
            "INSERT INTO preferences(key, value, updated_at_ms)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value, updated_at_ms = excluded.updated_at_ms",
            params![key, value, updated_at_ms],
        )?;
        Ok(())
    }

    pub fn get_preference(&self, key: &str) -> Result<Option<String>, DatabaseError> {
        self.connection
            .query_row("SELECT value FROM preferences WHERE key = ?1", [key], |row| row.get(0))
            .optional()
            .map_err(DatabaseError::from)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ChunkState {
    Queued,
    Running,
    Completed,
    Failed,
}

impl ChunkState {
    fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Completed => "completed",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NewChunk<'a> {
    pub id: &'a str,
    pub job_id: &'a str,
    pub ordinal: i64,
    pub start_ms: i64,
    pub end_ms: i64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ChunkRecord {
    pub id: String,
    pub job_id: String,
    pub ordinal: i64,
    pub start_ms: i64,
    pub end_ms: i64,
    pub state: String,
    pub transcript: Option<String>,
}

impl Database {
    pub fn create_chunk(&self, chunk: NewChunk<'_>) -> Result<(), DatabaseError> {
        self.connection.execute(
            "INSERT INTO chunks (id, job_id, ordinal, start_ms, end_ms, state)
             VALUES (?1, ?2, ?3, ?4, ?5, 'queued')",
            params![chunk.id, chunk.job_id, chunk.ordinal, chunk.start_ms, chunk.end_ms],
        )?;
        Ok(())
    }

    pub fn set_chunk_result(
        &self,
        id: &str,
        state: ChunkState,
        transcript: Option<&str>,
    ) -> Result<bool, DatabaseError> {
        let changed = self.connection.execute(
            "UPDATE chunks SET state = ?2, transcript = ?3 WHERE id = ?1",
            params![id, state.as_str(), transcript],
        )?;
        Ok(changed == 1)
    }

    pub fn list_chunks(&self, job_id: &str) -> Result<Vec<ChunkRecord>, DatabaseError> {
        let mut statement = self.connection.prepare(
            "SELECT id, job_id, ordinal, start_ms, end_ms, state, transcript
             FROM chunks WHERE job_id = ?1 ORDER BY ordinal ASC",
        )?;
        let rows = statement.query_map([job_id], |row| {
            Ok(ChunkRecord {
                id: row.get(0)?,
                job_id: row.get(1)?,
                ordinal: row.get(2)?,
                start_ms: row.get(3)?,
                end_ms: row.get(4)?,
                state: row.get(5)?,
                transcript: row.get(6)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DatabaseError::from)
    }
}

impl Database {
    pub fn list_jobs(&self, limit: usize) -> Result<Vec<JobRecord>, DatabaseError> {
        let mut statement = self.connection.prepare(
            "SELECT id, source, engine, state, created_at_ms, updated_at_ms,
                    source_name, output_path, model_fingerprint, error_message
             FROM jobs ORDER BY created_at_ms DESC LIMIT ?1",
        )?;
        let rows = statement.query_map([limit.min(100) as i64], |row| {
            Ok(JobRecord {
                id: row.get(0)?,
                source: row.get(1)?,
                engine: row.get(2)?,
                state: row.get(3)?,
                created_at_ms: row.get(4)?,
                updated_at_ms: row.get(5)?,
                source_name: row.get(6)?,
                output_path: row.get(7)?,
                model_fingerprint: row.get(8)?,
                error_message: row.get(9)?,
            })
        })?;
        rows.collect::<Result<Vec<_>, _>>().map_err(DatabaseError::from)
    }
}
