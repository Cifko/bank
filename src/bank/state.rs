//! The `State` module manages the accounts and processes transactions in a banking system.
use std::collections::HashMap;

use crate::bank::{Account, ClientId, Transaction, TransactionError};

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

    /// Retrieves all accounts in the state.
    pub fn get_all_accounts(&self) -> &HashMap<ClientId, Account> {
        &self.accounts
    }

    /// Processes a transaction, updating the account state accordingly.
    pub fn process_transaction(
        &mut self,
        transaction: Transaction,
    ) -> Result<(), TransactionError> {
        let account = self.get_or_create_account(transaction.get_client_id());
        account.process_transaction(transaction)
    }
}

#[cfg(test)]
mod tests {
    use crate::bank::{Transaction, TransactionType};

    #[test]
    fn test_account_creation() {
        let mut state = super::State::new();
        assert!(state.get_all_accounts().is_empty());
        state
            .process_transaction(Transaction::new(TransactionType::Deposit, 1, 1, Some(1000)))
            .unwrap();
        let accounts = state.get_all_accounts();
        assert_eq!(accounts.len(), 1);
        assert!(accounts.contains_key(&1));
    }
}
