//! Original ListenFree PortableSession::search and clearSearchHistory
//! (09e69cfe, portable_session.cpp:395,1050–1055,1427).
//! The local profile owns at most 20 explicit terms. A single ordered worker
//! commits each snapshot before reporting it; a clear cannot race an older
//! write and resurrect the history. No search terms enter logs or backups.
use sqlx::SqlitePool;
use tokio::sync::{mpsc, watch};

const LIMIT: usize = 20;
const MAX_TERM: usize = 200;

pub enum Command {
    Record(String),
    Clear,
}

fn valid_term(raw: &str) -> bool {
    let term = raw.trim();
    !term.is_empty()
        && term.chars().count() <= MAX_TERM
        && !term.chars().any(char::is_control)
        // Preserve the original "http" exclusion, including capitalized URL
        // schemes so pasted signed/share URLs never land in history.
        && !term.get(..4).is_some_and(|s| s.eq_ignore_ascii_case("http"))
}
impl Command {
    pub fn record(raw: &str) -> Option<Self> {
        valid_term(raw).then(|| Self::Record(raw.trim().to_owned()))
    }
}

#[derive(Clone)]
pub enum Update {
    Pending,
    Rows(Vec<String>),
    Failed,
}

async fn load(pool: &SqlitePool) -> sqlx::Result<Vec<String>> {
    let rows: Vec<String> =
        sqlx::query_scalar("SELECT term FROM online_search_history ORDER BY position LIMIT 20")
            .fetch_all(pool)
            .await?;
    Ok(rows.into_iter().filter(|term| valid_term(term)).collect())
}

fn apply(rows: &mut Vec<String>, command: Command) {
    match command {
        Command::Record(term) if valid_term(&term) => {
            let term = term.trim();
            rows.retain(|old| old != term);
            rows.insert(0, term.to_owned());
            rows.truncate(LIMIT);
        }
        Command::Clear => rows.clear(),
        Command::Record(_) => {}
    }
}

async fn persist(pool: &SqlitePool, rows: &[String]) -> sqlx::Result<()> {
    let mut tx = pool.begin().await?;
    sqlx::query("DELETE FROM online_search_history")
        .execute(&mut *tx)
        .await?;
    for (position, term) in rows.iter().enumerate() {
        sqlx::query("INSERT INTO online_search_history(position,term) VALUES(?,?)")
            .bind(position as i64)
            .bind(term)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await
}

/// No per-query UI-thread I/O or background timer. The bounded channel is
/// FIFO; the receiver owns all writes and does not publish an uncommitted row.
pub fn start(pool: SqlitePool) -> (mpsc::Sender<Command>, watch::Receiver<Update>) {
    let (commands, mut input) = mpsc::channel(32);
    let (published, output) = watch::channel(Update::Pending);
    meliora_core::RUNTIME.spawn(async move {
        let mut rows = match load(&pool).await {
            Ok(rows) => {
                published.send_replace(Update::Rows(rows.clone()));
                Some(rows)
            }
            Err(_) => {
                published.send_replace(Update::Failed);
                None
            }
        };

        while let Some(command) = input.recv().await {
            // A failed startup read is not an empty database; retry loading
            // instead of writing over unknown history.
            let previous = match rows.as_ref() {
                Some(previous) => previous.clone(),
                None => match load(&pool).await {
                    Ok(previous) => previous,
                    Err(_) => {
                        published.send_replace(Update::Failed);
                        continue;
                    }
                },
            };
            let mut next = previous.clone();
            let clear = matches!(command, Command::Clear);
            apply(&mut next, command);
            // Clear always commits even when the normalized view is empty.
            if (clear || next != previous) && persist(&pool, &next).await.is_err() {
                published.send_replace(Update::Failed);
                rows = None;
                continue;
            }
            published.send_replace(Update::Rows(next.clone()));
            rows = Some(next);
        }
    });
    (commands, output)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::create_test_pool;
    use std::time::Duration;

    #[test]
    fn original_recent_first_twenty_and_no_links() {
        let mut rows = Vec::new();
        for index in 0..25 {
            apply(
                &mut rows,
                Command::record(&format!("  term {index}  ")).unwrap(),
            );
        }
        assert_eq!(rows.len(), 20);
        assert_eq!(rows.first().unwrap(), "term 24");
        assert_eq!(rows.last().unwrap(), "term 5");
        apply(&mut rows, Command::record("term 7").unwrap());
        assert_eq!(rows[0], "term 7");
        assert_eq!(rows.iter().filter(|t| t.as_str() == "term 7").count(), 1);
        for text in [
            "",
            "   ",
            "https://example.invalid/secret",
            "HTTP://example.invalid",
            "broken\nterm",
        ] {
            assert!(Command::record(text).is_none());
        }
        assert!(Command::record(&"x".repeat(201)).is_none());
    }

    #[tokio::test]
    async fn actual_db_fifo_clear_and_restart() {
        let (_dir, pool) = create_test_pool("online-search-history").await;
        let (writer, mut output) = start(pool.clone());
        writer
            .send(Command::record("alpha").unwrap())
            .await
            .unwrap();
        writer.send(Command::record("beta").unwrap()).await.unwrap();
        writer.send(Command::Clear).await.unwrap();
        writer
            .send(Command::record("after clear").unwrap())
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                output.changed().await.unwrap();
                let update = output.borrow_and_update().clone();
                match update {
                    Update::Rows(rows) if rows == ["after clear"] => break,
                    Update::Failed => panic!("history worker failed"),
                    _ => {}
                }
            }
        })
        .await
        .unwrap();
        assert_eq!(load(&pool).await.unwrap(), vec!["after clear"]);
        drop(writer);
        let (writer, mut output) = start(pool.clone());
        output.changed().await.unwrap();
        assert!(
            matches!(&*output.borrow_and_update(),Update::Rows(rows) if rows==&["after clear"])
        );
        writer.send(Command::Clear).await.unwrap();
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                output.changed().await.unwrap();
                match &*output.borrow_and_update() {
                    Update::Rows(rows) if rows.is_empty() => break,
                    Update::Failed => panic!("clear failed"),
                    _ => {}
                }
            }
        })
        .await
        .unwrap();
        assert!(load(&pool).await.unwrap().is_empty());
    }
}
