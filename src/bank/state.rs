//! The `State` module manages the accounts and processes transactions in a banking system.
use std::collections::HashMap;

use super::{
    account::{Account, TransactionError},
    transaction::Transaction,
    types::ClientId,
};

/// Represents the state of the banking system, including all accounts.
pub struct State {
    /// A map of client IDs to their respective accounts.
    accounts: HashMap<ClientId, Account>,
}

impl State {
    /// Creates a new instance of `State` with an empty accounts map.
    pub fn new() -> Self {
        State {
            accounts: HashMap::new(),
        }
    }

    /// Retrieves an account by client ID, or creates a new one if it doesn't exist.
    pub fn get_or_create_account(&mut self, client_id: ClientId) -> &mut Account {
        self.accounts
            .entry(client_id)
            .or_insert_with(|| Account::new(client_id))
    }

    /// All accounts in the state.
    pub fn accounts(&self) -> &HashMap<ClientId, Account> {
        &self.accounts
    }

    /// Processes a transaction, updating the account state accordingly.
    pub fn process_transaction(
        &mut self,
        transaction: Transaction,
    ) -> Result<(), TransactionError> {
        let account = self.get_or_create_account(transaction.client_id());
        account.process_transaction(transaction)
    }
}

#[cfg(test)]
mod tests {
    use super::{State, Transaction, TransactionError};
    use crate::bank::transaction::TransactionType;

    #[test]
    fn test_account_creation() {
        let mut state = State::new();
        assert!(state.accounts().is_empty());
        state
            .process_transaction(Transaction::new(TransactionType::Deposit, 1, 1, Some(1000)))
            .unwrap();
        let accounts = state.accounts();
        assert_eq!(accounts.len(), 1);
        assert!(accounts.contains_key(&1));
    }

    #[test]
    fn test_transactions_are_routed_by_client() {
        let mut state = State::new();
        state
            .process_transaction(Transaction::new(TransactionType::Deposit, 1, 1, Some(1000)))
            .unwrap();
        state
            .process_transaction(Transaction::new(TransactionType::Deposit, 2, 2, Some(500)))
            .unwrap();
        assert_eq!(state.accounts().len(), 2);

        // Client 2 can't dispute a transaction that belongs to client 1.
        assert!(matches!(
            state.process_transaction(Transaction::new(TransactionType::Dispute, 2, 1, None)),
            Err(TransactionError::TransactionDoesNotExist)
        ));
        // Client 1 can.
        assert!(
            state
                .process_transaction(Transaction::new(TransactionType::Dispute, 1, 1, None))
                .is_ok()
        );
    }

    #[test]
    fn test_error_is_propagated() {
        let mut state = State::new();
        assert!(matches!(
            state.process_transaction(Transaction::new(
                TransactionType::Withdrawal,
                1,
                1,
                Some(1000)
            )),
            Err(TransactionError::InsufficientFunds)
        ));
    }
}
