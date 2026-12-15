//! The voice against the BRR Lab's: `voicePlay` of tools/brr_lab.html, run under Node, and voice::play
//! must give the same samples for the cases of RachaelSoundTest (which holds the lab's to Rachael's DSP).
//! Skipped without Node, except in CI.

use std::path::Path;
use std::process::Command;

use superdevkit_sfx::voice;

#[test]
fn the_voice_plays_what_the_lab_plays() {
    if Command::new("node").arg("--version").output().is_err() {
        let in_ci = std::env::var("CI").is_ok_and(|v| !v.is_empty() && v != "false");
        assert!(!in_ci, "no node, and in CI (CI is set) the lab's voice may not be skipped");
        eprintln!("no node: the lab's voice is not run");
        return;
    }
    let top = Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
    let lab = std::fs::read_to_string(top.join("tools/brr_lab.html")).unwrap();
    let core = lab.split("<script id=\"core\">").nth(1).and_then(|s| s.split("</script>").next()).expect("the lab's core");
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("core.js"), core).unwrap();
    std::fs::write(
        dir.path().join("run.js"),
        "const fs = require('fs'); const core = require('./core.js');\n\
         const out = core.voicePlay(new Uint8Array(fs.readFileSync(process.argv[2])), +process.argv[3], +process.argv[4]);\n\
         console.log(Array.from(out).join('\\n'));\n",
    )
    .unwrap();
    let golden = top.join("cli/src/test/resources/superdevkit/sfx/golden");
    for (file, pitch, volume) in [
        ("pcm16_44k.brr", 0x1000, 100),
        ("pcm16_44k.brr", 0x0800, 127),
        ("float_48k.brr", 0x2A3D, 64),
        ("pcm8_8k_up.brr", 0x3FFF, 127),
        ("pcm24_22k_stereo.brr", 0x0123, 90),
    ] {
        let brr = golden.join(file);
        let out = Command::new("node")
            .arg(dir.path().join("run.js"))
            .arg(&brr)
            .arg(pitch.to_string())
            .arg(volume.to_string())
            .output()
            .unwrap();
        assert!(out.status.success(), "node: {}", String::from_utf8_lossy(&out.stderr));
        let lab: Vec<i16> = String::from_utf8(out.stdout).unwrap().split_whitespace().map(|v| v.parse().unwrap()).collect();
        let ours = voice::play(&std::fs::read(&brr).unwrap(), pitch, volume);
        assert!(lab.len() > 100, "{file}: the lab played {} samples", lab.len());
        assert_eq!(ours, lab, "{file} at {pitch:#06x}, volume {volume}");
    }
}
