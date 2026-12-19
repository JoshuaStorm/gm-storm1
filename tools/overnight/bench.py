"""Host-only calibration exercises. Only the runner defines tests and timings."""

import os
import re
import resource
import signal
import subprocess
import tempfile
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
TASKS = [
    (
        "summary",
        "pub fn summary(errors: &[f64]) -> Option<[f64; 3]>",
        "Return mean, median (average middle pair), nearest-rank p95. Reject empty, negative or nonfinite input.",
        """assert_eq!(summary(&[]),None); assert!(summary(&[f64::NAN]).is_none()); assert!(summary(&[-1.]).is_none());
  assert_eq!(summary(&[3.,1.,2.,6.]),Some([3.,2.5,6.])); assert_eq!(summary(&(1..=20).map(f64::from).collect::<Vec<_>>()),Some([10.5,10.5,19.]));""",
    ),
    (
        "paired",
        "pub fn paired(a: &[[u8;3]], b: &[[u8;3]], keep: &[bool]) -> Option<Vec<f64>>",
        "Return per-kept-pixel CIEDE2000 errors in order using existing srgb_u8_to_lab and ciede2000 functions. Reject unequal lengths or empty selection.",
        """let a=[[0;3],[90;3],[255;3]]; let b=[[255;3],[0;3],[255;3]];
  assert!(paired(&a,&b,&[false;3]).is_none()); assert!(paired(&a,&b[..2],&[true;3]).is_none());
  let out=paired(&a,&b,&[true,false,true]).unwrap(); assert_eq!(out.len(),2); assert!((out[0]-100.).abs()<0.01 && out[1]==0.);""",
    ),
    (
        "clipping",
        "pub fn clipping(pixels: &[[u8;3]]) -> [usize;2]",
        "Count pixels with any zero and any 255 channel, respectively. A pixel may count for both.",
        "assert_eq!(clipping(&[]),[0,0]); assert_eq!(clipping(&[[0,0,0],[0,50,255],[99;3],[255;3]]),[2,2]);",
    ),
    (
        "tone",
        "pub fn tone(pixels: &[[u8;3]]) -> Option<Vec<f64>>",
        "For an ordered gray ramp return differences in Lab L* between successive samples, preserving sign. Use srgb_u8_to_lab. Reject fewer than two samples.",
        """assert!(tone(&[[0;3]]).is_none());let v=tone(&[[0;3],[255;3],[255;3],[0;3]]).unwrap();
  assert_eq!(v.len(),3); assert!(v[0]>99. && v[1]==0. && v[2]< -99.);""",
    ),
    (
        "rms",
        "pub fn rms_delta(on: &[u8], off: &[u8]) -> Option<f64>",
        "Compute RMS of signed differences between corresponding luma samples. Reject mismatched or empty slices.",
        "assert_eq!(rms_delta(&[],&[]),None);assert_eq!(rms_delta(&[1],&[]),None);assert_eq!(rms_delta(&[0,255],&[255,0]),Some(255.));",
    ),
    (
        "correlation",
        "pub fn lag_one(data: &[f64], width: usize) -> Option<[f64;2]>",
        "For a rectangular row-major residual field compute horizontal and vertical Pearson lag-one correlations separately over valid pairs without wrapping. Reject nonfinite data, bad dimensions and zero variance.",
        """assert!(lag_one(&[0.;9],3).is_none());assert!(lag_one(&[0.;7],3).is_none()); assert!(lag_one(&[],0).is_none());
  let [x,y]=lag_one(&[1.,-1.,1.,1.,-1.,1.,1.,-1.,1.],3).unwrap();assert!((x+1.).abs()<1e-9 && (y-1.).abs()<1e-9);""",
    ),
]
BENCH = {
    "summary": (
        "let a:Vec<_>=(0..8192).map(|i|((i*2797)%8192) as f64).collect();",
        "summary(bb(&a))",
    ),
    "paired": (
        "let a=vec![[37,92,123];128];let b=vec![[77,81,107];128];let m=vec![true;128];",
        "paired(bb(&a),bb(&b),bb(&m))",
    ),
    "clipping": (
        "let a:Vec<_>=(0..32768).map(|i|[i as u8,(i/7) as u8,(i/3) as u8]).collect();",
        "clipping(bb(&a))",
    ),
    "tone": ("let a:Vec<_>=(0..256).map(|i|[i as u8;3]).collect();", "tone(bb(&a))"),
    "rms": (
        "let a=vec![4u8;32768];let b=vec![254u8;32768];",
        "rms_delta(bb(&a),bb(&b))",
    ),
    "correlation": (
        "let a:Vec<_>=(0..16384).map(|i|((i*47)%251) as f64).collect();",
        "lag_one(bb(&a),128)",
    ),
}

# This task optimizes a real implementation, with the original as an oracle.
TASKS.append(
    (
        "de00",
        "pub fn ciede2000(lab1: [f64; 3], lab2: [f64; 3]) -> f64",
        "Optimize the supplied CIEDE2000 function for valid finite Lab colors. Absolute error must be <= 1e-9.",
        """
for i in 0..4096 {
    let lab = |n: i32| [(n%101) as f64, (n*31%255-127) as f64, (n*73%255-127) as f64];
    let a=lab(i);
    let b=lab(i*17);
    for t in [b,a,[50.,0.,0.]] {
        assert!((ciede2000(a,t)-super::ciede2000(a,t)).abs()<=1e-9);
    }
}
""",
    )
)
BENCH["de00"] = (
    "let pairs: Vec<_>=(0..1024).map(|i|([50., (i%101) as f64, -25.],[(i%100) as f64, -15., 33.])).collect();",
    "{for &(a,b) in bb(&pairs) {bb(ciede2000(a,b));}}",
)


def calibration():
    source = (ROOT / "crates/gm1-sim/src/calibration.rs").read_text()
    return source[
        source.index("fn srgb_to_linear") : source.index("pub fn identity_lut_33")
    ]


def extract(text, sig):
    match = re.search(r"```(?:rust|rs)?\s*([\s\S]*?)```", text)
    code = (match.group(1) if match else text).strip()
    # Restrict the exercise, independently of the OS sandbox.
    if (
        not code.startswith(sig)
        or len(code) > 12000
        or re.search(
            r"unsafe|include|std::(?:fs|net|process|io|env|thread)|print|dbg!|panic!|extern |#|macro_rules|\bmod\b",
            code,
        )
    ):
        raise ValueError("return only the function with the specified signature")
    return code


def driver(task):
    name, _, _, tests = task
    setup, call = BENCH[name]
    imports = "use super::{srgb_u8_to_lab,ciede2000};" if name != "de00" else ""
    return (
        """#![forbid(unsafe_code)]
    """
        + calibration()
        + """
    mod candidate {
        """
        + imports
        + """
        include!("candidate.rs");
    }
    mod check {
        use super::candidate::*;
        pub fn bench() {
            """
        + tests
        + """
            use std::hint::black_box as bb;
            """
        + setup
        + """
            let mut times=[0u128;7];
            for t in &mut times {
                let start=std::time::Instant::now();
                for _ in 0..64 {let _=bb("""
        + call
        + """);}
                *t=start.elapsed().as_nanos();
            }
            times.sort();
            println!("CHECK_PASSED {}",times[3]/64);
        }
    }
    fn main() { check::bench(); }
    """
    )


def limited():
    resource.setrlimit(resource.RLIMIT_FSIZE, (32 * 1024 * 1024,) * 2)
    resource.setrlimit(resource.RLIMIT_CORE, (0, 0))


def execute(args, folder, deadline, seconds):
    left = deadline - time.monotonic()
    if left <= 0:
        raise TimeoutError("run deadline")
    env = {"PATH": "/usr/bin:/bin", "TMPDIR": str(folder), "HOME": str(folder)}
    with tempfile.TemporaryFile() as log:
        proc = subprocess.Popen(
            args,
            cwd=folder,
            env=env,
            stdin=subprocess.DEVNULL,
            stdout=log,
            stderr=subprocess.STDOUT,
            start_new_session=True,
            preexec_fn=limited,  # noqa: PLW1509 - single-threaded CLI
        )
        try:
            proc.wait(timeout=min(left, seconds))
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
        log.seek(0)
        out = log.read(1600).decode(errors="replace")
        if proc.returncode:
            raise ValueError(out.replace(str(folder), ".") or f"exit {proc.returncode}")
        return out.strip()


def benchmark(task, code, rustc, deadline):
    with tempfile.TemporaryDirectory() as tmp:
        folder = Path(tmp).resolve()
        (folder / "candidate.rs").write_text(code)
        (folder / "check.rs").write_text(driver(task))
        # Bind paths as sandbox parameters, never substitute model text into commands.
        base = [
            "/usr/bin/sandbox-exec",
            "-D",
            "WORK=" + str(folder),
            "-D",
            "RUST=" + str(Path(rustc).parents[1]),
            "-p",
        ]
        profile = """(version 1)(allow default)(deny network*)(deny file-write*)
        (deny file-read* (subpath "/Users") (subpath "/Volumes"))
        (allow file-read* (subpath (param "WORK")) (subpath (param "RUST")))"""
        build = (
            profile
            + '(allow file-write* (subpath (param "WORK")) (literal "/dev/null"))'
        )
        execute(
            base
            + [
                build,
                rustc,
                "-O",
                "--edition=2021",
                "-Awarnings",
                "check.rs",
                "-o",
                "check",
            ],
            folder,
            deadline,
            45,
        )
        runtime = """(version 1)(deny default)
        (allow process-exec (subpath (param "WORK")))
        (allow file-read* (subpath (param "WORK")) (subpath "/usr") (subpath "/System")
            (subpath "/private/preboot") (subpath "/Library/Apple") (literal "/dev/null")
            (literal "/dev/urandom") (literal "/"))
        (allow file-read-metadata)(allow file-map-executable)(allow sysctl-read)"""
        out = execute(base + [runtime, "./check"], folder, deadline, 8)
        if not re.fullmatch(r"CHECK_PASSED [1-9][0-9]*", out):
            raise ValueError("unexpected benchmark output")
        return int(out.split()[1])
