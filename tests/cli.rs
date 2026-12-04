//! End-to-end tests: run the compiled binary on a CSV file and check what it prints.
use std::{
    path::{Path, PathBuf},
    process::{Command, Output},
};

const HEADER: &str = "client,available,held,total,locked";

fn run(input: &Path) -> Output {
    Command::new(env!("CARGO_BIN_EXE_bank"))
        .arg(input)
        .output()
        .expect("failed to run the binary")
}

/// Returns the output rows without the header, sorted, because the account order is not defined.
fn rows(output: &Output) -> Vec<String> {
    let stdout = String::from_utf8(output.stdout.clone()).expect("stdout is not UTF-8");
    let mut lines = stdout.lines();
    assert_eq!(
        lines.next(),
        Some(HEADER),
        "stdout must start with the header"
    );
    let mut rows: Vec<String> = lines.map(str::to_owned).collect();
    rows.sort();
    rows
}

/// Writes `content` to a temporary CSV file and returns its path.
fn fixture(name: &str, content: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    std::fs::write(&path, content).expect("failed to write the fixture");
    path
}

#[test]
fn sample_csv() {
    let output = run(&Path::new(env!("CARGO_MANIFEST_DIR")).join("sample.csv"));
    assert!(output.status.success());

    assert_eq!(
        rows(&output),
        [
            "1,1.5,0.0,1.5,false",
            "2,0.0,0.0,0.0,true",
            "3,1.1235,0.0,1.1235,false",
        ]
    );

    // Rejected transactions are reported on stderr, not on stdout.
    let stderr = String::from_utf8_lossy(&output.stderr);
    for message in [
        "Withdrawing non-positive amount",
        "Duplicate transaction",
        "Insufficient funds for transaction",
        "Transaction not in dispute",
        "Transaction is already in dispute",
        "Account is locked",
        "Transaction does not exist",
        "Depositing non-positive amount",
        "Error parsing csv",
    ] {
        assert!(stderr.contains(message), "missing on stderr: {message}");
    }
}

#[test]
fn disputes() {
    let input = fixture(
        "disputes.csv",
        "type,client,tx,amount\n\
         deposit,1,1,10.0\n\
         deposit,1,2,5.0\n\
         dispute,1,1,\n\
         deposit,2,3,10.0\n\
         dispute,2,3\n\
         resolve,2,3\n\
         deposit,3,4,10.0\n\
         dispute,3,4\n\
         chargeback,3,4\n\
         deposit,3,5,1.0\n\
         deposit,4,6,10.0\n\
         withdrawal,4,7,4.0\n\
         dispute,4,7\n\
         deposit,5,8,10.0\n\
         withdrawal,5,9,4.0\n\
         dispute,5,9\n\
         resolve,5,9\n\
         deposit,6,10,10.0\n\
         withdrawal,6,11,4.0\n\
         dispute,6,11\n\
         chargeback,6,11\n",
    );
    let output = run(&input);
    assert!(output.status.success());
    assert_eq!(
        rows(&output),
        [
            "1,5.0,10.0,15.0,false",
            "2,10.0,0.0,10.0,false",
            "3,0.0,0.0,0.0,true",
            "4,6.0,4.0,10.0,false",
            "5,6.0,0.0,6.0,false",
            "6,10.0,0.0,10.0,true",
        ]
    );
}

#[test]
fn missing_argument() {
    let output = Command::new(env!("CARGO_BIN_EXE_bank"))
        .output()
        .expect("failed to run the binary");
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("Usage"));
}

#[test]
fn missing_input_file() {
    let output = run(&Path::new(env!("CARGO_TARGET_TMPDIR")).join("does-not-exist.csv"));
    assert!(!output.status.success());
    assert!(output.stdout.is_empty());
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(stderr.contains("Failed to open the input file"));
    assert!(!stderr.contains("panicked"));
}
