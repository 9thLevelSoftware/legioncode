use super::{A2aTaskState, thread_task_state};

#[test]
fn a2a_tracks_latest_projected_run_by_ordinal() -> Result<(), Box<dyn std::error::Error>> {
    let db = rusqlite::Connection::open_in_memory()?;
    assert!(thread_task_state(&db, "thread").is_err());
    db.execute_batch("CREATE TABLE orchestration_v2_projection_runs(thread_id TEXT, ordinal INTEGER,status TEXT);
        INSERT INTO orchestration_v2_projection_runs VALUES ('thread',2,'waiting'),('thread',1,'completed'),('other',3,'failed');")?;
    assert_eq!(
        thread_task_state(&db, "thread")?,
        A2aTaskState::InputRequired
    );
    assert_eq!(thread_task_state(&db, "missing")?, A2aTaskState::Submitted);
    db.execute("UPDATE orchestration_v2_projection_runs SET status='completed' WHERE thread_id='thread' AND ordinal=2",[])?;
    assert_eq!(thread_task_state(&db, "thread")?, A2aTaskState::Completed);
    Ok(())
}
