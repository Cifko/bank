# Simple banking app
Reads transactions from a CSV file, applies them to client accounts and prints the final state of all accounts as CSV to stdout.

```
cargo run -- sample.csv > accounts.csv
```

The state of the system is in `State`. Whenever a transaction occurs it's sent to the account it belongs to. In case the account doesn't exist it is created. The account double checks if the transaction belongs to it (this is just in case the code is reused some place else, in this code it doesn't happen).

Amounts are stored as fixed-point integers (`i64`, 4 decimal places). The `total` is not stored, it's computed as `available + held` when the account is written out (`AccountRow`).

# Transactions
- deposit increases available. The amount must be positive.
- withdrawal decreases available. The amount must be positive and the account must have enough available funds.
- deposit and withdrawal must have a transaction id that the account hasn't seen yet, a duplicate is rejected and the original transaction is kept.
- dispute, resolve and chargeback refer to an earlier deposit or withdrawal of the same client. The amount column can be empty or missing (`dispute,1,3,` and `dispute,1,3` both work).

Disputes:
 - dispute for deposit works by locking the funds, moving them from available to held, the total amount doesn't change. Resolve moves them back. In case of a chargeback the held (and total) amount is decreased and the account is locked.
 - dispute for withdrawal is slightly different, the amount is added to held, the available doesn't change, so the total is increased by the disputed amount. Resolve removes it from held again. In case of a chargeback the held is decreased and the available is increased (the money was returned to the account), and the account is locked.

Decisions that are not obvious:
 - A locked account rejects every transaction, including disputes, resolves and chargebacks.
 - Disputing a deposit that was already spent makes available negative.
 - A resolved transaction can be disputed again.
 - Transaction ids are checked for duplicates per account, not globally.
 - A client can only dispute their own transactions.
 - An account is created by the first transaction for a client, even if that transaction is rejected. Such a client is in the output with zero balances.

# Tests
`cargo test` runs:
- unit tests for the account logic, the state and the CSV parsing (in `src/bank`),
- end-to-end tests in `tests/cli.rs`, which run the binary on `sample.csv` and on a dispute scenario and check the output.

`sample.csv` includes these cases:
- Insufficient funds
- Negative deposit and withdrawal
- Duplicate transaction id
- Transaction not in dispute
- Double dispute
- Resolve/chargeback for undisputed transaction
- Trying to dispute non existing transaction
- Sending transaction to a locked account
- Non-parsable row

Known issue: amounts are parsed through `f64` and truncated, so some values lose the last digit (`0.0003` is read as `0.0002`). The test for it, `test_parse_amount_is_not_truncated`, is ignored until that is fixed.

# Errors
A rejected transaction returns a `TransactionError` (using the `thiserror` crate) from the account through `State` to the main code, where it is logged together with the client and transaction id. Rows that can't be parsed are logged and skipped. Logs are written to stderr with `tracing`, so stdout contains only the resulting CSV. The log level can be changed with `RUST_LOG`.

The only errors that can panic the code are a failure to open the input file and a failure of the processing task.

# Safety and robustness, Efficiency
`State` is plain synchronous code. `main` doesn't call it directly, it sends the transactions through a channel to a task that owns the `State`. This way if we decide to use several incoming streams, it can handle it. The only problem is if there would be too much data. There is only one processing task, so even unrelated transactions (to different accounts) are waiting for each other. But since the code for handling a transaction is super simple this should not be an issue. It could happen if the code is more complex (e.g. reading a DB, or doing some cryptographic math on each transaction).

The file is not loaded at once, it's done line by line. Every accepted deposit and withdrawal is kept in memory, because it can be disputed later.
