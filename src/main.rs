use csv::{ReaderBuilder, Trim};
use tokio::sync::mpsc;
use tracing::error;
use tracing_subscriber::EnvFilter;

use crate::bank::{AccountRow, Transaction};

mod bank;

/// The size of the channel for processing transactions.
const CHANNEL_SIZE: usize = 100;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_writer(std::io::stderr)
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();

    let args = std::env::args().collect::<Vec<_>>();
    if args.len() != 2 {
        eprintln!("Usage: {} <input_csv_file>", args[0]);
        std::process::exit(1);
    }
    let input_file = &args[1];

    let (sender, mut receiver) = mpsc::channel::<Transaction>(CHANNEL_SIZE);
    let mut state = bank::State::new();

    let handle = tokio::spawn(async move {
        while let Some(transaction) = receiver.recv().await {
            let client_id = transaction.get_client_id();
            let tx_id = transaction.get_transaction_id();
            if let Err(e) = state.process_transaction(transaction) {
                error!(error=%e, client=%client_id, tx_id=%tx_id, "Error processing transaction");
            }
        }
        state
    });

    let mut reader = ReaderBuilder::new()
        .trim(Trim::All)
        .flexible(true)
        .from_path(input_file)
        .expect("Failed to read CSV file");

    for transaction in reader.deserialize() {
        match transaction {
            Ok(transaction) => {
                if let Err(e) = sender.send(transaction).await {
                    error!(error= %e, "Error sending transaction");
                }
            }
            Err(e) => {
                error!(error=%e, "Error parsing csv")
            }
        }
    }

    drop(sender); // Close the sender to signal no more transactions will be sent
    let state = handle
        .await
        .expect("Failed to join the state handling task");

    let mut writer = csv::Writer::from_writer(std::io::stdout());
    for account in state.get_all_accounts().values() {
        if let Err(e) = writer.serialize(AccountRow::from(account)) {
            error!(error = %e, "Error writing account");
        }
    }
}
