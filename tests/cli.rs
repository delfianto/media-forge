use std::process::Command;

#[test]
fn video_commands_are_exposed_but_video_quality_metrics_are_not() {
    let help = Command::new(env!("CARGO_BIN_EXE_media-forge"))
        .arg("--help")
        .output()
        .unwrap();
    assert!(help.status.success());
    assert!(
        String::from_utf8_lossy(&help.stdout).contains("video"),
        "the video command family should be listed"
    );

    let video_help = Command::new(env!("CARGO_BIN_EXE_media-forge"))
        .args(["video", "--help"])
        .output()
        .unwrap();
    assert!(video_help.status.success());
    let stdout = String::from_utf8_lossy(&video_help.stdout);
    for subcommand in ["probe", "encode", "batch"] {
        assert!(stdout.contains(subcommand), "missing `{subcommand}`");
    }

    let vmaf = Command::new(env!("CARGO_BIN_EXE_media-forge"))
        .arg("vmaf")
        .output()
        .unwrap();
    assert!(!vmaf.status.success());
    assert!(String::from_utf8_lossy(&vmaf.stderr).contains("unrecognized subcommand"));
}
