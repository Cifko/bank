//! Account management and transaction processing for a banking system.
use std::collections::{HashMap, HashSet};

use serde::Serialize;
use thiserror::Error;

use crate::bank::{
    DECIMAL_PRECISION, Transaction, TransactionId, TransactionType,
    types::{ClientId, Money},
};

fn serialize_money<S>(money: &Money, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    (*money as f64 / DECIMAL_PRECISION).serialize(serializer)
}

/// Adds two amounts, returning an error instead of overflowing.
fn add(a: Money, b: Money) -> Result<Money, TransactionError> {
    a.checked_add(b).ok_or(TransactionError::ArithmeticOverflow)
}

/// Subtracts two amounts, returning an error instead of overflowing.
fn sub(a: Money, b: Money) -> Result<Money, TransactionError> {
    a.checked_sub(b).ok_or(TransactionError::ArithmeticOverflow)
}

/// CSV output row for an account.
#[derive(Serialize)]
pub struct AccountRow {
    client: ClientId,
    #[serde(serialize_with = "serialize_money")]
    available: Money,
    #[serde(serialize_with = "serialize_money")]
    held: Money,
    #[serde(serialize_with = "serialize_money")]
    total: Money,
    locked: bool,
}

impl From<&Account> for AccountRow {
    fn from(a: &Account) -> Self {
        AccountRow {
            client: a.client_id,
            available: a.available,
            held: a.held,
            total: a.available.saturating_add(a.held),
            locked: a.locked,
        }
    }
}

/// Represents a bank account for a client.
#[derive(Default)]
pub struct Account {
    /// The unique identifier for the client.
    client_id: ClientId,

    /// The available balance in the account.
    available: Money,

    /// The held amount in the account for disputed transactions.
    held: Money,

    /// Indicates whether the account is locked.
    locked: bool,

    /// A map of transactions associated with this account.
    transactions: HashMap<TransactionId, Transaction>,

    /// A set of transaction IDs that are currently in dispute.
    in_dispute: HashSet<TransactionId>,
}

impl Account {
    /// Creates a new account for the given client ID.
    pub fn new(client_id: ClientId) -> Self {
        Account {
            client_id,
            ..Default::default()
        }
    }

    #[cfg(test)]
    fn total(&self) -> Money {
        self.available.saturating_add(self.held)
    }

    /// Deposits the specified amount into the account.
    fn deposit(&mut self, amount: Money) -> Result<(), TransactionError> {
        if amount > 0 {
            self.available = add(self.available, amount)?;
            Ok(())
        } else {
            Err(TransactionError::DepositNonPositiveAmount)
        }
    }

    /// Withdraws the specified amount from the account. Returns an error if there are insufficient funds.
    fn withdraw(&mut self, amount: Money) -> Result<(), TransactionError> {
        if amount > 0 {
            if self.available >= amount {
                self.available = sub(self.available, amount)?;
                Ok(())
            } else {
                Err(TransactionError::InsufficientFunds)
            }
        } else {
            Err(TransactionError::WithdrawNonPositiveAmount)
        }
    }

    /// Marks a transaction as disputed. If the transaction is a deposit, it moves the amount from available to held. If it's a withdrawal, it adds the amount to held.
    /// Returns an error if the transaction is already in dispute or if the transaction doesn't exists.
    fn dispute(&mut self, transaction_id: TransactionId) -> Result<(), TransactionError> {
        if self.in_dispute.contains(&transaction_id) {
            return Err(TransactionError::AlreadyInDispute);
        }
        if let Some(tx) = self.transactions.get(&transaction_id) {
            match tx.get_type() {
                TransactionType::Deposit => {
                    let amount = tx.get_amount().unwrap_or(0);
                    // Compute both values first, so a failure leaves the account untouched.
                    let available = sub(self.available, amount)?;
                    let held = add(self.held, amount)?;
                    self.available = available;
                    self.held = held;
                }
                TransactionType::Withdrawal => {
                    self.held = add(self.held, tx.get_amount().unwrap_or(0))?;
                }
                _ => return Err(TransactionError::InvalidTransaction),
            }
            self.in_dispute.insert(transaction_id);
            Ok(())
        } else {
            Err(TransactionError::TransactionDoesNotExist)
        }
    }

    /// Resolves a disputed transaction, moving the amount back to available if it was a deposit, or reducing held if it was a withdrawal.
    /// Returns an error if the transaction is not in dispute or if the transaction doesn't exist.
    fn resolve(&mut self, transaction_id: TransactionId) -> Result<(), TransactionError> {
        if !self.in_dispute.contains(&transaction_id) {
            return Err(TransactionError::NotInDispute);
        }
        if let Some(tx) = self.transactions.get(&transaction_id) {
            match tx.get_type() {
                TransactionType::Deposit => {
                    let amount = tx.get_amount().unwrap_or(0);
                    // Compute both values first, so a failure leaves the account untouched.
                    let available = add(self.available, amount)?;
                    let held = sub(self.held, amount)?;
                    self.available = available;
                    self.held = held;
                }
                TransactionType::Withdrawal => {
                    self.held = sub(self.held, tx.get_amount().unwrap_or(0))?;
                }
                _ => return Err(TransactionError::InvalidTransaction),
            }
            self.in_dispute.remove(&transaction_id);
            Ok(())
        } else {
            Err(TransactionError::TransactionDoesNotExist)
        }
    }

    /// Charges back a disputed transaction, locking the account and moving the held amount to total if it was a deposit, or returning the held amount to available if it was a withdrawal.
    /// Returns an error if the transaction is not in dispute or if the transaction doesn't exist.
    fn chargeback(&mut self, transaction_id: TransactionId) -> Result<(), TransactionError> {
        if !self.in_dispute.contains(&transaction_id) {
            return Err(TransactionError::NotInDispute);
        }
        if let Some(tx) = self.transactions.get(&transaction_id) {
            match tx.get_type() {
                TransactionType::Deposit => {
                    self.held = sub(self.held, tx.get_amount().unwrap_or(0))?;
                }
                TransactionType::Withdrawal => {
                    let amount = tx.get_amount().unwrap_or(0);
                    // Compute both values first, so a failure leaves the account untouched.
                    let available = add(self.available, amount)?;
                    let held = sub(self.held, amount)?;
                    self.available = available;
                    self.held = held;
                }
                _ => return Err(TransactionError::InvalidTransaction),
            }
            self.locked = true;
            self.in_dispute.remove(&transaction_id);
            Ok(())
        } else {
            Err(TransactionError::TransactionDoesNotExist)
        }
    }

    /// Processes a transaction based on its type.
    /// Returns an error if the account is locked or if the transaction is invalid.
    pub fn process_transaction(
        &mut self,
        transaction: Transaction,
    ) -> Result<(), TransactionError> {
        if transaction.get_client_id() != self.client_id {
            return Err(TransactionError::NotForThisAccount);
        }

        if self.locked {
            return Err(TransactionError::AccountLocked);
        }

        match transaction.get_type() {
            TransactionType::Deposit => {
                let tx_id = transaction.get_transaction_id();
                if self.transactions.contains_key(&tx_id) {
                    return Err(TransactionError::DuplicateTransaction);
                }
                let amount = transaction
                    .get_amount()
                    .ok_or(TransactionError::InvalidTransaction)?;
                self.deposit(amount)?;
                self.transactions.insert(tx_id, transaction);
            }
            TransactionType::Withdrawal => {
                let tx_id = transaction.get_transaction_id();
                if self.transactions.contains_key(&tx_id) {
                    return Err(TransactionError::DuplicateTransaction);
                }
                let amount = transaction
                    .get_amount()
                    .ok_or(TransactionError::InvalidTransaction)?;
                self.withdraw(amount)?;
                self.transactions.insert(tx_id, transaction);
            }
            TransactionType::Dispute => {
                self.dispute(transaction.get_transaction_id())?;
            }
            TransactionType::Resolve => {
                self.resolve(transaction.get_transaction_id())?;
            }
            TransactionType::Chargeback => {
                self.chargeback(transaction.get_transaction_id())?;
            }
        }
        Ok(())
    }
}

/// Errors that can occur during transaction processing.
#[derive(Error, Debug)]
pub enum TransactionError {
    #[error("Insufficient funds for transaction")]
    InsufficientFunds,
    #[error("Account is locked")]
    AccountLocked,
    #[error("Invalid transaction")]
    InvalidTransaction,
    #[error("Transaction is already in dispute")]
    AlreadyInDispute,
    #[error("Transaction not in dispute")]
    NotInDispute,
    #[error("Transaction is not for this account")]
    NotForThisAccount,
    #[error("Transaction does not exist")]
    TransactionDoesNotExist,
    #[error("Depositing non-positive amount")]
    DepositNonPositiveAmount,
    #[error("Withdrawing non-positive amount")]
    WithdrawNonPositiveAmount,
    #[error("Duplicate transaction")]
    DuplicateTransaction,
    #[error("Arithmetic overflow")]
    ArithmeticOverflow,
}

#[cfg(test)]
mod tests {
    use crate::bank::{
        Account, AccountRow, TransactionError, TransactionType, transaction::Transaction,
        types::Money,
    };

    #[test]
    fn test_wrong_account() {
        let mut account = Account::new(1);
        let transaction = Transaction::new(
            TransactionType::Deposit,
            2, // Different client ID
            1,
            Some(1000),
        );
        assert!(matches!(
            account.process_transaction(transaction),
            Err(TransactionError::NotForThisAccount)
        ));
    }

    #[test]
    fn test_deposit() {
        let mut account = Account::new(1);
        let transaction = Transaction::new(TransactionType::Deposit, 1, 2, Some(1000));
        assert!(account.process_transaction(transaction).is_ok());
        assert_eq!(account.available, 1000);
        assert_eq!(account.total(), 1000);
    }

    #[test]
    fn test_withdrawal() {
        let mut account = Account::new(1);
        account.deposit(2000).unwrap();
        let transaction = Transaction::new(TransactionType::Withdrawal, 1, 2, Some(1000));
        assert!(account.process_transaction(transaction).is_ok());
        assert_eq!(account.available, 1000);
        assert_eq!(account.total(), 1000);
    }

    #[test]
    fn test_withdrawal_insufficient_funds() {
        let mut account = Account::new(1);
        let transaction = Transaction::new(TransactionType::Withdrawal, 1, 2, Some(1000));
        assert!(matches!(
            account.process_transaction(transaction),
            Err(TransactionError::InsufficientFunds)
        ));
    }

    #[test]
    fn test_invalid_dispute() {
        let mut account = Account::new(1);
        let transaction = Transaction::new(TransactionType::Dispute, 1, 2, None);
        assert!(matches!(
            account.process_transaction(transaction),
            Err(TransactionError::TransactionDoesNotExist)
        ));
    }

    #[test]
    fn test_dispute() {
        let mut account = Account::new(1);
        let transaction = Transaction::new(TransactionType::Deposit, 1, 2, Some(1000));
        assert!(account.process_transaction(transaction).is_ok());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 2, None);
        assert!(account.process_transaction(dispute_tx).is_ok());
        assert_eq!(account.available, 0);
        assert_eq!(account.held, 1000);
    }

    #[test]
    fn test_double_dispute() {
        let mut account = Account::new(1);
        let transaction = Transaction::new(TransactionType::Deposit, 1, 2, Some(1000));
        assert!(account.process_transaction(transaction).is_ok());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 2, None);
        assert!(account.process_transaction(dispute_tx.clone()).is_ok());
        assert!(matches!(
            account.process_transaction(dispute_tx),
            Err(TransactionError::AlreadyInDispute)
        ));
    }

    #[test]
    fn test_resolve() {
        let mut account = Account::new(1);
        let transaction = Transaction::new(TransactionType::Deposit, 1, 2, Some(1000));
        assert!(account.process_transaction(transaction).is_ok());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 2, None);
        assert!(account.process_transaction(dispute_tx).is_ok());
        let resolve_tx = Transaction::new(TransactionType::Resolve, 1, 2, None);
        assert!(account.process_transaction(resolve_tx).is_ok());
        assert_eq!(account.available, 1000);
        assert_eq!(account.held, 0);
    }

    #[test]
    fn test_deposit_chargeback() {
        let mut account = Account::new(1);
        let transaction = Transaction::new(TransactionType::Deposit, 1, 2, Some(1000));
        assert!(account.process_transaction(transaction).is_ok());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 2, None);
        assert!(account.process_transaction(dispute_tx).is_ok());
        let chargeback_tx = Transaction::new(TransactionType::Chargeback, 1, 2, None);
        assert!(account.process_transaction(chargeback_tx).is_ok());
        assert_eq!(account.available, 0);
        assert_eq!(account.held, 0);
        assert!(account.locked);
    }

    #[test]
    fn test_withdraw_chargeback() {
        let mut account = Account::new(1);
        account.deposit(2000).unwrap();
        let transaction = Transaction::new(TransactionType::Withdrawal, 1, 2, Some(1000));
        assert!(account.process_transaction(transaction).is_ok());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 2, None);
        assert!(account.process_transaction(dispute_tx).is_ok());
        let chargeback_tx = Transaction::new(TransactionType::Chargeback, 1, 2, None);
        assert!(account.process_transaction(chargeback_tx).is_ok());
        assert_eq!(account.available, 2000);
        assert_eq!(account.held, 0);
        assert!(account.locked);
    }

    #[test]
    fn test_deposit_non_positive_amount() {
        let mut account = Account::new(1);
        for (tx_id, amount) in [(1, 0), (2, -1000)] {
            let transaction = Transaction::new(TransactionType::Deposit, 1, tx_id, Some(amount));
            assert!(matches!(
                account.process_transaction(transaction),
                Err(TransactionError::DepositNonPositiveAmount)
            ));
        }
        assert_eq!(account.total(), 0);
        assert!(account.transactions.is_empty());
    }

    #[test]
    fn test_withdrawal_non_positive_amount() {
        let mut account = Account::new(1);
        account.deposit(2000).unwrap();
        for (tx_id, amount) in [(1, 0), (2, -1000)] {
            let transaction = Transaction::new(TransactionType::Withdrawal, 1, tx_id, Some(amount));
            assert!(matches!(
                account.process_transaction(transaction),
                Err(TransactionError::WithdrawNonPositiveAmount)
            ));
        }
        assert_eq!(account.available, 2000);
        assert!(account.transactions.is_empty());
    }

    #[test]
    fn test_missing_amount() {
        let mut account = Account::new(1);
        for tx_type in [TransactionType::Deposit, TransactionType::Withdrawal] {
            let transaction = Transaction::new(tx_type, 1, 1, None);
            assert!(matches!(
                account.process_transaction(transaction),
                Err(TransactionError::InvalidTransaction)
            ));
        }
        assert_eq!(account.total(), 0);
    }

    #[test]
    fn test_duplicate_transaction() {
        let mut account = Account::new(1);
        let deposit = Transaction::new(TransactionType::Deposit, 1, 2, Some(1000));
        assert!(account.process_transaction(deposit).is_ok());

        // Neither a deposit nor a withdrawal may reuse an existing transaction ID.
        let duplicate_deposit = Transaction::new(TransactionType::Deposit, 1, 2, Some(5000));
        assert!(matches!(
            account.process_transaction(duplicate_deposit),
            Err(TransactionError::DuplicateTransaction)
        ));
        let duplicate_withdrawal = Transaction::new(TransactionType::Withdrawal, 1, 2, Some(500));
        assert!(matches!(
            account.process_transaction(duplicate_withdrawal),
            Err(TransactionError::DuplicateTransaction)
        ));
        assert_eq!(account.available, 1000);

        // The original transaction is kept, so a dispute holds the original amount.
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 2, None);
        assert!(account.process_transaction(dispute_tx).is_ok());
        assert_eq!(account.held, 1000);
    }

    #[test]
    fn test_failed_withdrawal_is_not_stored() {
        let mut account = Account::new(1);
        let withdrawal = Transaction::new(TransactionType::Withdrawal, 1, 2, Some(1000));
        assert!(account.process_transaction(withdrawal).is_err());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 2, None);
        assert!(matches!(
            account.process_transaction(dispute_tx),
            Err(TransactionError::TransactionDoesNotExist)
        ));
    }

    #[test]
    fn test_resolve_and_chargeback_not_in_dispute() {
        let mut account = Account::new(1);
        let transaction = Transaction::new(TransactionType::Deposit, 1, 2, Some(1000));
        assert!(account.process_transaction(transaction).is_ok());
        for tx_type in [TransactionType::Resolve, TransactionType::Chargeback] {
            let transaction = Transaction::new(tx_type, 1, 2, None);
            assert!(matches!(
                account.process_transaction(transaction),
                Err(TransactionError::NotInDispute)
            ));
        }
        assert_eq!(account.available, 1000);
        assert_eq!(account.held, 0);
        assert!(!account.locked);
    }

    #[test]
    fn test_dispute_again_after_resolve() {
        let mut account = Account::new(1);
        let transaction = Transaction::new(TransactionType::Deposit, 1, 2, Some(1000));
        assert!(account.process_transaction(transaction).is_ok());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 2, None);
        assert!(account.process_transaction(dispute_tx.clone()).is_ok());
        let resolve_tx = Transaction::new(TransactionType::Resolve, 1, 2, None);
        assert!(account.process_transaction(resolve_tx).is_ok());
        assert!(account.process_transaction(dispute_tx).is_ok());
        assert_eq!(account.available, 0);
        assert_eq!(account.held, 1000);
    }

    #[test]
    fn test_dispute_of_spent_deposit_makes_available_negative() {
        let mut account = Account::new(1);
        let deposit = Transaction::new(TransactionType::Deposit, 1, 1, Some(1000));
        assert!(account.process_transaction(deposit).is_ok());
        let withdrawal = Transaction::new(TransactionType::Withdrawal, 1, 2, Some(600));
        assert!(account.process_transaction(withdrawal).is_ok());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 1, None);
        assert!(account.process_transaction(dispute_tx).is_ok());
        assert_eq!(account.available, -600);
        assert_eq!(account.held, 1000);
        assert_eq!(account.total(), 400);
    }

    #[test]
    fn test_withdrawal_dispute_and_resolve() {
        let mut account = Account::new(1);
        account.deposit(2000).unwrap();
        let transaction = Transaction::new(TransactionType::Withdrawal, 1, 2, Some(1000));
        assert!(account.process_transaction(transaction).is_ok());

        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 2, None);
        assert!(account.process_transaction(dispute_tx).is_ok());
        assert_eq!(account.available, 1000);
        assert_eq!(account.held, 1000);
        assert_eq!(account.total(), 2000);

        let resolve_tx = Transaction::new(TransactionType::Resolve, 1, 2, None);
        assert!(account.process_transaction(resolve_tx).is_ok());
        assert_eq!(account.available, 1000);
        assert_eq!(account.held, 0);
        assert_eq!(account.total(), 1000);
        assert!(!account.locked);
    }

    #[test]
    fn test_locked_account_rejects_everything() {
        let mut account = Account::new(1);
        let deposit = Transaction::new(TransactionType::Deposit, 1, 1, Some(1000));
        assert!(account.process_transaction(deposit).is_ok());
        let other_deposit = Transaction::new(TransactionType::Deposit, 1, 2, Some(500));
        assert!(account.process_transaction(other_deposit).is_ok());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 1, None);
        assert!(account.process_transaction(dispute_tx).is_ok());
        let chargeback_tx = Transaction::new(TransactionType::Chargeback, 1, 1, None);
        assert!(account.process_transaction(chargeback_tx).is_ok());
        assert!(account.locked);

        let rejected = [
            Transaction::new(TransactionType::Deposit, 1, 3, Some(1000)),
            Transaction::new(TransactionType::Withdrawal, 1, 4, Some(100)),
            Transaction::new(TransactionType::Dispute, 1, 2, None),
        ];
        for transaction in rejected {
            assert!(matches!(
                account.process_transaction(transaction),
                Err(TransactionError::AccountLocked)
            ));
        }
        assert_eq!(account.available, 500);
        assert_eq!(account.held, 0);
    }

    #[test]
    fn test_account_row_total_is_available_plus_held() {
        let mut account = Account::new(7);
        let deposit = Transaction::new(TransactionType::Deposit, 7, 1, Some(1000));
        assert!(account.process_transaction(deposit).is_ok());
        let other_deposit = Transaction::new(TransactionType::Deposit, 7, 2, Some(500));
        assert!(account.process_transaction(other_deposit).is_ok());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 7, 1, None);
        assert!(account.process_transaction(dispute_tx).is_ok());

        let row = AccountRow::from(&account);
        assert_eq!(row.client, 7);
        assert_eq!(row.available, 500);
        assert_eq!(row.held, 1000);
        assert_eq!(row.total, 1500);
        assert!(!row.locked);
    }

    #[test]
    fn test_deposit_overflow() {
        let mut account = Account::new(1);
        let deposit = Transaction::new(TransactionType::Deposit, 1, 1, Some(Money::MAX));
        assert!(account.process_transaction(deposit).is_ok());
        let overflowing = Transaction::new(TransactionType::Deposit, 1, 2, Some(1));
        assert!(matches!(
            account.process_transaction(overflowing),
            Err(TransactionError::ArithmeticOverflow)
        ));
        assert_eq!(account.available, Money::MAX);
        // The rejected deposit is not stored.
        assert!(!account.transactions.contains_key(&2));
    }

    #[test]
    fn test_dispute_overflow_leaves_account_untouched() {
        let mut account = Account::new(1);
        // Withdrawals that are disputed push `held` up to the maximum.
        account.deposit(Money::MAX).unwrap();
        let withdrawal = Transaction::new(TransactionType::Withdrawal, 1, 1, Some(Money::MAX));
        assert!(account.process_transaction(withdrawal).is_ok());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 1, None);
        assert!(account.process_transaction(dispute_tx).is_ok());
        assert_eq!(account.available, 0);
        assert_eq!(account.held, Money::MAX);

        // Disputing a deposit now: `available - amount` works, `held + amount` overflows.
        let deposit = Transaction::new(TransactionType::Deposit, 1, 2, Some(1000));
        assert!(account.process_transaction(deposit).is_ok());
        let dispute_tx = Transaction::new(TransactionType::Dispute, 1, 2, None);
        assert!(matches!(
            account.process_transaction(dispute_tx),
            Err(TransactionError::ArithmeticOverflow)
        ));

        // Neither field changed and the transaction is not marked as disputed.
        assert_eq!(account.available, 1000);
        assert_eq!(account.held, Money::MAX);
        assert!(!account.in_dispute.contains(&2));
    }

    #[test]
    fn test_account_row_total_saturates() {
        let mut account = Account::new(1);
        account.available = Money::MAX;
        account.held = 1;
        assert_eq!(AccountRow::from(&account).total, Money::MAX);
    }
}
