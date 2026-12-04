use csv::{ReaderBuilder, Trim};
use tokio::sync::mpsc;
use tracing::error;
use tracing_subscriber::EnvFilter;

mod bank;

/// The size of the channel for processing transactions.
const CHANNEL_SIZE: usize = 100;

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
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

    let (sender, receiver) = mpsc::channel(CHANNEL_SIZE);
    let mut state = bank::State::new(receiver);

    let handle = tokio::spawn(async move {
        state.run().await;
        state
    });

    let mut reader = ReaderBuilder::new()
        .trim(Trim::All)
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
        if let Err(e) = writer.serialize(account) {
            error!(error= %e, "Error writing account");
        }
    }
}
