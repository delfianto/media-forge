use std::path::{Path, PathBuf};
use std::process::Command;

fn binary() -> Command {
    Command::new(env!("CARGO_BIN_EXE_media-forge"))
}

fn fixture(name: &str) -> String {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/fixtures")
        .join(name)
        .display()
        .to_string()
}

fn temp_output(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!(
        "media-forge-cli-test-{}-{name}",
        std::process::id()
    ))
}

#[test]
#[ignore = "requires system ffprobe"]
fn probe_prints_stream_metadata() {
    let output = binary()
        .args(["video", "probe", &fixture("multitrack.mkv")])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("320x240"));
    assert!(stdout.contains("Audio tracks"));
    assert!(stdout.contains("jpn"));
    assert!(stdout.contains("Subtitle tracks"));
}

#[test]
#[ignore = "requires system ffprobe"]
fn probe_json_is_machine_readable() {
    let output = binary()
        .args(["video", "probe", &fixture("multitrack.mkv"), "--json"])
        .output()
        .unwrap();
    assert!(output.status.success());
    let parsed: serde_json::Value = serde_json::from_slice(&output.stdout).expect("valid JSON");
    assert_eq!(parsed["width"], 320);
    assert_eq!(parsed["height"], 240);
    assert_eq!(parsed["audioTracks"].as_array().unwrap().len(), 2);
    assert_eq!(parsed["subtitleTracks"].as_array().unwrap().len(), 2);
}

#[test]
#[ignore = "requires system ffprobe"]
fn dry_run_prints_the_command_without_writing_output() {
    let output_path = temp_output("dry-run.mkv");
    let _ = std::fs::remove_file(&output_path);
    let output = binary()
        .args([
            "video",
            "encode",
            &fixture("sdr_8bit.mp4"),
            "--output",
            output_path.to_str().unwrap(),
            "--encoder",
            "x264",
            "--preset",
            "ultrafast",
            "--crf",
            "30",
            "--dry-run",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("-c:v libx264"));
    assert!(stdout.contains("-crf:v 30"));
    assert!(!output_path.exists(), "dry run must not write output");
}

#[test]
#[ignore = "requires system ffprobe"]
fn an_existing_output_is_refused_without_overwrite() {
    let output_path = temp_output("existing.mkv");
    std::fs::write(&output_path, b"placeholder").unwrap();
    let output = binary()
        .args([
            "video",
            "encode",
            &fixture("sdr_8bit.mp4"),
            "--output",
            output_path.to_str().unwrap(),
            "--encoder",
            "x264",
        ])
        .output()
        .unwrap();
    let _ = std::fs::remove_file(&output_path);
    assert!(!output.status.success());
    assert!(String::from_utf8_lossy(&output.stderr).contains("already exists"));
}

#[test]
#[ignore = "requires system ffmpeg/ffprobe"]
fn encode_writes_a_real_output_file() {
    let output_path = temp_output("real.mkv");
    let _ = std::fs::remove_file(&output_path);
    let output = binary()
        .args([
            "video",
            "encode",
            &fixture("sdr_8bit.mp4"),
            "--output",
            output_path.to_str().unwrap(),
            "--encoder",
            "x264",
            "--preset",
            "ultrafast",
            "--crf",
            "35",
            "--overwrite",
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let metadata = std::fs::metadata(&output_path).expect("output should exist");
    assert!(metadata.len() > 1000);
    let _ = std::fs::remove_file(&output_path);
}

#[test]
#[ignore = "requires system ffprobe"]
fn batch_dry_run_discovers_fixture_videos() {
    let destination =
        std::env::temp_dir().join(format!("media-forge-batch-test-{}", std::process::id()));
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures");
    let output = binary()
        .args([
            "video",
            "batch",
            source.to_str().unwrap(),
            "--dest",
            destination.to_str().unwrap(),
            "--encoder",
            "x264",
            "--preset",
            "ultrafast",
            "--dry-run",
        ])
        .output()
        .unwrap();
    let _ = std::fs::remove_dir_all(&destination);
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let stdout = String::from_utf8_lossy(&output.stdout);
    assert!(stdout.contains("Found 4 video file(s)."), "{stdout}");
    assert!(stdout.contains("-c:v libx264"));
}
