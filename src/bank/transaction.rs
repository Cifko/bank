//! Transaction module for handling various types of banking transactions.
use serde::{Deserialize, de};

use crate::bank::{
    DECIMAL_PRECISION, TransactionId,
    types::{ClientId, Money},
};

/// Enum representing the type of transaction.
#[derive(Deserialize, Debug, Clone)]
#[serde(rename_all = "lowercase")]
pub enum TransactionType {
    Deposit,
    Withdrawal,
    Dispute,
    Resolve,
    Chargeback,
}

/// Custom deserializer for monetary values to handle fixed-point representation.
fn deserialize_money<'de, D>(deserializer: D) -> Result<Option<Money>, D::Error>
where
    D: de::Deserializer<'de>,
{
    let value: Option<f64> = Option::deserialize(deserializer)?;
    Ok(value.map(|v| (v * DECIMAL_PRECISION) as Money))
}

/// Represents a banking transaction.
#[derive(Deserialize, Debug, Clone)]
pub struct Transaction {
    /// The type of transaction (e.g., Deposit, Withdrawal, etc.)
    #[serde(rename = "type")]
    tx_type: TransactionType,

    /// The unique identifier for the client associated with this transaction.
    #[serde(rename = "client")]
    client_id: ClientId,

    /// The unique identifier for this transaction.
    #[serde(rename = "tx")]
    transaction_id: TransactionId,

    /// The amount involved in the transaction, if applicable.
    #[serde(rename = "amount", deserialize_with = "deserialize_money")]
    amount: Option<Money>,
}

impl Transaction {
    /// Gets the type of the transaction.
    pub fn get_type(&self) -> &TransactionType {
        &self.tx_type
    }

    /// Gets the amount of the transaction, if applicable.
    pub fn get_amount(&self) -> Option<Money> {
        self.amount
    }

    /// Gets the transaction ID.
    pub fn get_transaction_id(&self) -> TransactionId {
        self.transaction_id
    }

    /// Gets the client ID associated with this transaction.
    pub fn get_client_id(&self) -> ClientId {
        self.client_id
    }

    #[cfg(test)]
    pub fn new(
        tx_type: TransactionType,
        client_id: ClientId,
        transaction_id: TransactionId,
        amount: Option<Money>,
    ) -> Self {
        Transaction {
            tx_type,
            client_id,
            transaction_id,
            amount,
        }
    }
}

#[cfg(test)]
mod tests {
    use csv::{ReaderBuilder, Trim};

    use super::{Transaction, TransactionType};

    /// Parses CSV text with the same reader settings as `main`.
    fn parse(input: &str) -> Vec<Result<Transaction, csv::Error>> {
        ReaderBuilder::new()
            .trim(Trim::All)
            .flexible(true)
            .from_reader(input.as_bytes())
            .deserialize()
            .collect()
    }

    fn parse_one(row: &str) -> Transaction {
        let input = format!("type,client,tx,amount\n{row}\n");
        let mut rows = parse(&input);
        assert_eq!(rows.len(), 1);
        rows.remove(0).expect("row should parse")
    }

    #[test]
    fn test_parse_deposit() {
        let tx = parse_one("deposit,1,2,1.5");
        assert!(matches!(tx.get_type(), TransactionType::Deposit));
        assert_eq!(tx.get_client_id(), 1);
        assert_eq!(tx.get_transaction_id(), 2);
        assert_eq!(tx.get_amount(), Some(15000));
    }

    #[test]
    fn test_parse_all_types() {
        assert!(matches!(
            parse_one("withdrawal,1,2,1.0").get_type(),
            TransactionType::Withdrawal
        ));
        assert!(matches!(
            parse_one("dispute,1,2,").get_type(),
            TransactionType::Dispute
        ));
        assert!(matches!(
            parse_one("resolve,1,2,").get_type(),
            TransactionType::Resolve
        ));
        assert!(matches!(
            parse_one("chargeback,1,2,").get_type(),
            TransactionType::Chargeback
        ));
    }

    #[test]
    fn test_parse_trims_whitespace() {
        let input = "type, client, tx, amount\n deposit , 1 , 2 , 1.5 \n";
        let tx = parse(input).remove(0).expect("row should parse");
        assert_eq!(tx.get_client_id(), 1);
        assert_eq!(tx.get_transaction_id(), 2);
        assert_eq!(tx.get_amount(), Some(15000));
    }

    #[test]
    fn test_parse_missing_amount() {
        // With and without the trailing comma.
        assert_eq!(parse_one("dispute,1,2,").get_amount(), None);
        assert_eq!(parse_one("dispute,1,2").get_amount(), None);
    }

    #[test]
    fn test_parse_amount_precision() {
        assert_eq!(parse_one("deposit,1,2,1").get_amount(), Some(10000));
        assert_eq!(parse_one("deposit,1,2,1.1234").get_amount(), Some(11234));
        assert_eq!(parse_one("deposit,1,2,0.0001").get_amount(), Some(1));
        assert_eq!(parse_one("deposit,1,2,-1.5").get_amount(), Some(-15000));
    }

    #[test]
    #[ignore = "known bug: amounts go through f64 and are truncated (0.0003 -> 0.0002)"]
    fn test_parse_amount_is_not_truncated() {
        assert_eq!(parse_one("deposit,1,2,0.0003").get_amount(), Some(3));
        assert_eq!(parse_one("deposit,1,2,1.005").get_amount(), Some(10050));
    }

    #[test]
    fn test_parse_invalid_rows() {
        let input = "type,client,tx,amount\n\
                     transfer,1,2,1.0\n\
                     deposit,abc,2,1.0\n\
                     deposit,1,-2,1.0\n\
                     deposit,1,2,abc\n\
                     deposit,70000,2,1.0\n\
                     non-parsable\n\
                     deposit,1,3,2.0\n";
        let rows = parse(input);
        assert_eq!(rows.len(), 7);
        assert!(rows[..6].iter().all(Result::is_err));
        // A bad row doesn't stop the rows after it from being parsed.
        assert_eq!(rows[6].as_ref().unwrap().get_transaction_id(), 3);
    }
}
