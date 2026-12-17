use std::path::{Path, PathBuf};
use std::process::Command;

fn unique_temp_dir(label: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!(
        "gm1_cli_{label}_{}_{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn single_shot_dir(root: &Path) -> PathBuf {
    let mut dirs: Vec<PathBuf> = std::fs::read_dir(root)
        .unwrap()
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.is_dir()
                && p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("shot-"))
        })
        .collect();
    dirs.sort();
    assert_eq!(
        dirs.len(),
        1,
        "expected 1 published shot in {}",
        root.display()
    );
    dirs.pop().unwrap()
}

#[test]
fn cli_capture_dir_and_resume_shot_across_processes() {
    let bin = env!("CARGO_BIN_EXE_gm1-sim");
    let root = unique_temp_dir("resume_shot");
    let dir1 = root.join("run1");
    let dir2 = root.join("run2");
    let dir3 = root.join("run3");
    let dir_bad = root.join("run_bad");

    // 1. Capture first shot in a fresh process.
    let out1 = Command::new(bin)
        .args(["--capture-dir", dir1.to_str().unwrap()])
        .output()
        .expect("run gm1-sim --capture-dir");
    assert!(
        out1.status.success(),
        "run1 failed: {}",
        String::from_utf8_lossy(&out1.stderr)
    );
    let shot1 = single_shot_dir(&dir1);
    assert!(shot1.join("primary.png").is_file());
    assert!(shot1.join("resume.bin").is_file());

    // 2. Resume from shot1 in two separate fresh processes; each must produce the exact same next shot.
    let out2 = Command::new(bin)
        .args([
            "--resume-shot",
            shot1.to_str().unwrap(),
            "--capture-dir",
            dir2.to_str().unwrap(),
        ])
        .output()
        .expect("run gm1-sim --resume-shot (1)");
    assert!(
        out2.status.success(),
        "run2 failed: {}",
        String::from_utf8_lossy(&out2.stderr)
    );
    let shot2 = single_shot_dir(&dir2);

    let out3 = Command::new(bin)
        .args([
            "--resume-shot",
            shot1.to_str().unwrap(),
            "--capture-dir",
            dir3.to_str().unwrap(),
        ])
        .output()
        .expect("run gm1-sim --resume-shot (2)");
    assert!(
        out3.status.success(),
        "run3 failed: {}",
        String::from_utf8_lossy(&out3.stderr)
    );
    let shot3 = single_shot_dir(&dir3);

    let png2 = std::fs::read(shot2.join("primary.png")).unwrap();
    let png3 = std::fs::read(shot3.join("primary.png")).unwrap();
    assert_eq!(
        png2, png3,
        "resuming the same shot twice in separate processes must yield identical next frames"
    );

    // 3. Damage resume.bin and verify --resume-shot rejects it without publishing any photo.
    let damaged_shot = root.join("damaged_shot");
    std::fs::create_dir_all(&damaged_shot).unwrap();
    std::fs::copy(shot1.join("primary.png"), damaged_shot.join("primary.png")).unwrap();
    let mut receipt = std::fs::read(shot1.join("resume.bin")).unwrap();
    receipt[10] ^= 0xFF;
    std::fs::write(damaged_shot.join("resume.bin"), &receipt).unwrap();

    let out_bad = Command::new(bin)
        .args([
            "--resume-shot",
            damaged_shot.to_str().unwrap(),
            "--capture-dir",
            dir_bad.to_str().unwrap(),
        ])
        .output()
        .expect("run gm1-sim --resume-shot (damaged)");
    assert!(
        !out_bad.status.success(),
        "damaged receipt must fail with non-zero exit status"
    );
    assert!(
        !dir_bad.exists(),
        "rejected resume must not create or publish into capture-dir"
    );

    let _ = std::fs::remove_dir_all(&root);
}
