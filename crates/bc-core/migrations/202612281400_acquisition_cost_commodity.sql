-- The currency an acquisition cost is in, set exactly when the cost is.
--
-- A stored cost gets its currency in `../src/cost_currency.rs` when the ledger
-- next opens, because a cost on an account that names no commodity takes the
-- display currency, which only the configuration holds.
ALTER TABLE accounts ADD COLUMN acquisition_cost_commodity TEXT -- commodity code
    CHECK (acquisition_cost_commodity IS NULL OR acquisition_cost IS NOT NULL);
