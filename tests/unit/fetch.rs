use super::*;

#[test]
fn a_copy_is_kept_under_its_own_path_and_nowhere_else() {
    let into = Path::new("/run/user/1000/rexy/fetched");
    let copy = |path| kept(into, path);
    assert_eq!(copy("/home/me/notes.txt"), into.join("home/me/notes.txt"));
    // Whatever a server says the path is, the copy is under the one directory.
    assert_eq!(copy("/../../etc/./passwd"), into.join("etc/passwd"));
    assert_eq!(copy("../x"), into.join("x"));
}

/// Run as `tests/live.rs` is, against a disposable Rex server.
#[tokio::test]
#[ignore = "requires REXY_TEST_SERVER pointing to a disposable Rex server"]
async fn live_a_file_is_fetched_whole_and_a_directory_is_not() {
    use std::os::unix::fs::PermissionsExt;
    let endpoint = std::env::var("REXY_TEST_SERVER").expect("explicit test endpoint required");
    assert!(
        endpoint.starts_with("unix://") && endpoint.contains("rexy") && endpoint.contains("/work/"),
        "refusing to mutate a non-test Rex server"
    );
    let work = std::env::temp_dir().join(format!("rexy-fetch-{}", std::process::id()));
    let (there, here) = (work.join("there"), work.join("here"));
    fs::create_dir_all(&there).unwrap();
    // More than goes in one message.
    let large = "0123456789abcdef".repeat(40_000);
    fs::write(there.join("large.txt"), &large).unwrap();
    // A pane in the directory, where the file is known by its name alone.
    let mut rex = std::process::Command::new("rex");
    let rex = rex.args(["-S", &endpoint, "--autostart=false", "new", "fetch", "--shell=none"]);
    let rex = rex.args(["--keep-open", "--json", "-c"]).arg(&there).args(["--", "/bin/sh"]);
    let made: serde_json::Value = serde_json::from_slice(&rex.output().unwrap().stdout).unwrap();
    let session = made["session_id"].as_str().unwrap();
    let pane = made["initial_windows"][0]["block_ids"][0].as_str().unwrap();
    let control = wire::Control::connect(&endpoint, None, None).await.unwrap();
    // A file is given only to a client of its pane's session.
    control.rpc.call("session.attach", json!({"session_id": session})).await.unwrap();
    let fetched =
        |path: &'static str| fetch(&control.rpc, &control.target, session, pane, path, &here);
    let copy = fetched("large.txt").await.unwrap();
    assert_eq!(copy, kept(&here, &there.join("large.txt").to_string_lossy()));
    assert_eq!(fs::read_to_string(&copy).unwrap(), large);
    assert_eq!(fs::metadata(&copy).unwrap().permissions().mode() & 0o777, 0o400);
    // Fetched again, the copy is as the file is now.
    fs::write(there.join("large.txt"), "changed\n").unwrap();
    assert_eq!(fs::read_to_string(fetched("large.txt").await.unwrap()).unwrap(), "changed\n");
    // Asked for twice at once, as by two clicks, it comes whole both times.
    fs::write(there.join("large.txt"), &large).unwrap();
    let (first, second) = tokio::join!(fetched("large.txt"), fetched("large.txt"));
    assert_eq!((first.unwrap(), second.unwrap()), (copy.clone(), copy.clone()));
    assert_eq!(fs::read_to_string(&copy).unwrap(), large);
    // Only a file is fetched, and nothing is left where one is not, or of
    // what was on its way.
    assert!(fetched(".").await.is_err() && fetched("nowhere.txt").await.is_err());
    let held = |folder: &Path| fs::read_dir(folder).unwrap().count();
    assert_eq!((held(copy.parent().unwrap()), held(&here)), (1, 1));
    let ended = json!({"session_id": session});
    control.rpc.call("session.destroy", ended).await.unwrap();
    fs::remove_dir_all(work).unwrap();
}
