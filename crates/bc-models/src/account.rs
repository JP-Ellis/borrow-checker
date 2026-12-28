//! Account domain types.

use jiff::Timestamp;

use crate::CommodityId;
use crate::TagId;

crate::define_id!(AccountId, "account");

/// The classification of an account in the chart of accounts.
///
/// Re-exported from the crate root as [`crate::AccountType`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
#[serde(rename_all = "snake_case")]
pub enum Type {
    /// Money you own (bank accounts, cash, investments).
    Asset,
    /// Money you owe (credit cards, loans).
    Liability,
    /// Net worth (assets minus liabilities).
    Equity,
    /// Money coming in.
    Income,
    /// Money going out.
    Expense,
}

/// Error returned when an account field fails validation.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ValidationError {
    /// The name must be non-empty.
    #[error("account name must not be empty")]
    EmptyName,
}

/// A financial account in the chart of accounts.
///
/// # Example
///
/// ```
/// use bc_models::{Account, AccountType};
///
/// let account = Account::builder()
///     .name("Checking")
///     .account_type(AccountType::Asset)
///     .build();
///
/// assert_eq!(account.name(), "Checking");
/// assert!(account.is_active());
/// ```
// NOTE: the field docstrings propagate to the setter methods on the builder, so
// keep them accurate and self-contained.
#[derive(bon::Builder, Debug, Clone, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct Account {
    /// Stable, opaque identifier for this account (a prefixed `UUIDv7`).
    /// Defaults to a freshly generated value; only supply this when
    /// re-hydrating a record from storage.
    #[builder(default)]
    id: AccountId,

    /// Display name shown in reports and the user interface. Must not be empty
    /// — [`Account::set_name`] enforces this on mutation, but the builder does
    /// not validate at construction time.
    #[builder(into)]
    name: String,

    /// Classification in the chart of accounts. Determines how the account
    /// contributes to the balance sheet and P&L statements.
    ///
    /// A sub-account (one with a `parent_id`) must share the root ancestor's
    /// type; this invariant is enforced by `bc-core`, not here.
    #[expect(
        clippy::struct_field_names,
        reason = "account_type is the idiomatic name; renaming to avoid the lint would obscure intent"
    )]
    account_type: Type,

    /// Commodities this account is declared to hold, in display order. The
    /// declaration is advisory: a posting in a commodity outside a non-empty
    /// list is written anyway and raises a `bc_core::Warning`, so this is not
    /// an invariant a reader may rely on. An empty list declares nothing and
    /// warns about nothing. When non-empty, the *first* entry is used as the
    /// default commodity for display purposes. Defaults to empty.
    #[builder(default)]
    commodities: Vec<CommodityId>,

    /// Optional free-text description providing context about this account.
    /// Defaults to `None`; supply a value to surface it in reports and exports.
    #[builder(into)]
    description: Option<String>,

    /// Parent account ID, if this is a sub-account.
    ///
    /// `None` indicates a root account whose [`Type`] is authoritative.
    /// `Some(id)` indicates a child whose type must match its root ancestor
    /// (enforced in `bc-core`, not here, as the model can only inspect the id,
    /// without access to the underlying account).
    parent_id: Option<AccountId>,

    /// Tags for cross-cutting labels (e.g. reporting categories). Applied at the
    /// account level; individual transactions and postings carry their own tags.
    /// Defaults to empty; managed in `bc-core`.
    #[builder(default)]
    tag_ids: Vec<TagId>,

    /// Date the asset was acquired. Used as the depreciation baseline start
    /// date. Setting any acquisition field marks the account as a physical asset.
    acquisition_date: Option<jiff::civil::Date>,

    /// Cost of acquisition, in the currency it was paid in. Used as the
    /// straight-line depreciation basis.
    acquisition_cost: Option<crate::Amount>,

    /// Depreciation method applied to this asset. `None` means no depreciation is
    /// tracked.
    depreciation_policy: Option<crate::valuation::DepreciationPolicy>,

    /// Timestamp recorded when this account was first persisted. Defaults to
    /// [`jiff::Timestamp::now()`].
    #[builder(default = jiff::Timestamp::now())]
    created_at: Timestamp,

    /// Timestamp at which this account was archived, or `None` if still active.
    /// Set via [`Account::archive`]; do not assign directly via the builder
    /// unless re-hydrating an already-archived record.
    archived_at: Option<Timestamp>,

    /// Business date on which this account started existing. `None` means no
    /// declared start, and so no lower bound on transaction dates.
    ///
    /// Distinct from `created_at`, which records when the row was written, and
    /// from `archived_at`, which controls visibility rather than describing a
    /// date in the account's life.
    opened_on: Option<jiff::civil::Date>,

    /// Business date on which this account stopped existing. `None` means the
    /// account is still open.
    ///
    /// Orthogonal to `archived_at`: an account closed years ago is still wanted
    /// in reports covering the years it was open, so closing does not archive.
    closed_on: Option<jiff::civil::Date>,
}

impl Account {
    /// Returns the account ID.
    #[inline]
    #[must_use = "returns the account's ID and changes nothing"]
    pub fn id(&self) -> &AccountId {
        &self.id
    }

    /// Returns the account name.
    #[inline]
    #[must_use = "returns the account's name and changes nothing"]
    pub fn name(&self) -> &str {
        &self.name
    }

    /// Sets the account name, rejecting empty strings.
    ///
    /// # Errors
    ///
    /// Returns [`ValidationError::EmptyName`] if `name` is empty.
    #[inline]
    #[expect(
        clippy::shadow_reuse,
        reason = "shadowing `name` with its owned form is the idiomatic conversion pattern"
    )]
    pub fn set_name(&mut self, name: impl Into<String>) -> Result<(), ValidationError> {
        let name = name.into();
        if name.is_empty() {
            return Err(ValidationError::EmptyName);
        }
        self.name = name;
        Ok(())
    }

    /// Returns the account type.
    #[inline]
    #[must_use = "returns the account's type and changes nothing"]
    pub fn account_type(&self) -> Type {
        self.account_type
    }

    /// Returns the allowed commodities (empty = unrestricted).
    #[inline]
    #[must_use = "returns the allowed commodities; an empty slice means unrestricted"]
    pub fn commodities(&self) -> &[CommodityId] {
        &self.commodities
    }

    /// Returns the first commodity as the display default.
    #[inline]
    #[must_use = "returns the display default commodity, if any are listed"]
    pub fn default_commodity(&self) -> Option<&CommodityId> {
        self.commodities.first()
    }

    /// Returns the description, if any.
    #[inline]
    #[must_use = "returns the account's description, if any, and changes nothing"]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    /// Returns the parent account ID, if any.
    #[inline]
    #[must_use = "returns the parent account's ID, or `None` if there is none"]
    pub fn parent_id(&self) -> Option<&AccountId> {
        self.parent_id.as_ref()
    }

    /// Returns the tag IDs associated with this account.
    #[inline]
    #[must_use = "returns the IDs of the tags on this account and changes nothing"]
    pub fn tag_ids(&self) -> &[TagId] {
        &self.tag_ids
    }

    /// Returns the creation timestamp.
    #[inline]
    #[must_use = "returns when the account was created and changes nothing"]
    pub fn created_at(&self) -> &Timestamp {
        &self.created_at
    }

    /// Returns the archive timestamp, if archived.
    #[inline]
    #[must_use = "returns when the account was archived, or `None` if it was not"]
    pub fn archived_at(&self) -> Option<&Timestamp> {
        self.archived_at.as_ref()
    }

    /// Returns `true` if the account has not been archived.
    #[inline]
    #[must_use = "returns whether the account is unarchived and changes nothing"]
    pub fn is_active(&self) -> bool {
        self.archived_at.is_none()
    }

    /// Returns the asset acquisition date, if recorded.
    #[inline]
    #[must_use = "returns the asset's acquisition date, if recorded"]
    pub fn acquisition_date(&self) -> Option<jiff::civil::Date> {
        self.acquisition_date
    }

    /// Returns the asset acquisition cost, if recorded.
    #[inline]
    #[must_use = "returns the asset's acquisition cost, if recorded"]
    pub fn acquisition_cost(&self) -> Option<&crate::Amount> {
        self.acquisition_cost.as_ref()
    }

    /// Returns the depreciation policy, if set.
    #[inline]
    #[must_use = "returns the account's depreciation policy, if set"]
    pub fn depreciation_policy(&self) -> Option<&crate::valuation::DepreciationPolicy> {
        self.depreciation_policy.as_ref()
    }

    /// Archives the account at the given timestamp.
    ///
    /// This is a no-op if the account is already archived; the original
    /// archive timestamp is preserved.
    #[inline]
    pub fn archive(&mut self, at: Timestamp) {
        if self.archived_at.is_none() {
            self.archived_at = Some(at);
        }
    }

    /// Returns the date the account started existing, if declared.
    #[inline]
    #[must_use = "returns the declared opening date of the account, if any"]
    pub fn opened_on(&self) -> Option<jiff::civil::Date> {
        self.opened_on
    }

    /// Returns the date the account stopped existing, if closed.
    #[inline]
    #[must_use = "returns the closing date of the account, if closed"]
    pub fn closed_on(&self) -> Option<jiff::civil::Date> {
        self.closed_on
    }

    /// Sets the date the account started existing.
    #[inline]
    pub fn set_opened_on(&mut self, opened_on: Option<jiff::civil::Date>) {
        self.opened_on = opened_on;
    }

    /// Sets the date the account stopped existing.
    #[inline]
    pub fn set_closed_on(&mut self, closed_on: Option<jiff::civil::Date>) {
        self.closed_on = closed_on;
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use jiff::civil::date;
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::CommodityId;

    #[test]
    fn account_id_has_correct_prefix() {
        assert!(AccountId::new().to_string().starts_with("account_"));
    }

    #[test]
    fn account_is_active_when_not_archived() {
        let acct = Account::builder()
            .name("Checking")
            .account_type(Type::Asset)
            .created_at(jiff::Timestamp::now())
            .build();
        assert!(acct.is_active());
    }

    #[test]
    fn account_with_parent_records_parent_id() {
        let parent_id = AccountId::new();
        let acct = Account::builder()
            .name("Savings")
            .account_type(Type::Asset)
            .parent_id(parent_id.clone())
            .created_at(jiff::Timestamp::now())
            .build();
        assert_eq!(acct.parent_id(), Some(&parent_id));
    }

    #[test]
    fn account_root_has_no_parent() {
        let acct = Account::builder()
            .name("Assets")
            .account_type(Type::Asset)
            .created_at(jiff::Timestamp::now())
            .build();
        assert!(acct.parent_id().is_none());
    }

    #[test]
    fn account_builder_constructs_account() {
        use jiff::Timestamp;
        let id = AccountId::new();
        let acct = Account::builder()
            .id(id.clone())
            .name("Savings")
            .account_type(Type::Asset)
            .created_at(Timestamp::now())
            .build();
        assert_eq!(acct.id(), &id);
        assert_eq!(acct.name(), "Savings");
        assert_eq!(acct.commodities(), []);
        assert!(acct.is_active());
    }

    #[test]
    fn account_default_commodity_is_first() {
        let id1 = CommodityId::new();
        let id2 = CommodityId::new();
        let acct = Account::builder()
            .name("Brokerage")
            .account_type(Type::Asset)
            .commodities(vec![id1.clone(), id2])
            .created_at(jiff::Timestamp::now())
            .build();
        assert_eq!(acct.default_commodity(), Some(&id1));
    }

    #[test]
    fn set_name_rejects_empty() {
        let mut acct = Account::builder()
            .name("Checking")
            .account_type(Type::Asset)
            .created_at(jiff::Timestamp::now())
            .build();
        acct.set_name("New Name".to_owned())
            .expect("non-empty name should succeed");
        assert!(acct.set_name(String::new()).is_err());
    }

    #[test]
    fn account_type_variants_exist() {
        _ = (
            Type::Asset,
            Type::Liability,
            Type::Equity,
            Type::Income,
            Type::Expense,
        );
    }

    #[test]
    fn account_created_at_defaults_to_current_time() {
        let before = jiff::Timestamp::now();
        let acct = Account::builder()
            .name("Defaults Test")
            .account_type(Type::Asset)
            .build();
        let after = jiff::Timestamp::now();
        assert!(acct.created_at() >= &before);
        assert!(acct.created_at() <= &after);
    }

    #[test]
    fn account_archive() {
        use jiff::Timestamp;
        let mut acct = Account::builder()
            .name("Old Account")
            .account_type(Type::Asset)
            .created_at(Timestamp::now())
            .build();
        assert!(acct.is_active());
        acct.archive(Timestamp::now());
        assert!(!acct.is_active());
    }

    #[test]
    fn account_archive_is_noop_when_already_archived() {
        use jiff::Timestamp;
        let first_ts = Timestamp::now();
        let mut acct = Account::builder()
            .name("Old Account")
            .account_type(Type::Asset)
            .created_at(Timestamp::now())
            .archived_at(first_ts)
            .build();
        assert!(!acct.is_active());
        let original_archived_at = acct.archived_at().copied();
        // Archiving again with a different timestamp must not overwrite the original
        acct.archive(Timestamp::now());
        assert_eq!(acct.archived_at(), original_archived_at.as_ref());
    }

    #[test]
    fn set_name_accepts_str_reference() {
        let mut acct = Account::builder()
            .name("Checking")
            .account_type(Type::Asset)
            .build();
        acct.set_name("Savings").expect("&str should be accepted");
        assert_eq!(acct.name(), "Savings");
    }

    #[test]
    fn account_default_has_no_acquisition_fields() {
        let acct = Account::builder()
            .name("House")
            .account_type(Type::Asset)
            .build();
        assert!(acct.acquisition_date().is_none());
        assert!(acct.acquisition_cost().is_none());
        assert!(acct.depreciation_policy().is_none());
    }

    #[test]
    fn account_with_acquisition_fields_round_trips() {
        use rust_decimal_macros::dec;

        use crate::valuation::DepreciationPolicy;
        let acct = Account::builder()
            .name("House")
            .account_type(Type::Asset)
            .acquisition_date(date(2020, 6, 1))
            .acquisition_cost(crate::Amount::new(dec!(650_000), "AUD"))
            .depreciation_policy(DepreciationPolicy::StraightLine {
                annual_rate: dec!(0.025),
            })
            .build();
        assert_eq!(acct.acquisition_date(), Some(date(2020, 6, 1)));
        assert_eq!(
            acct.acquisition_cost(),
            Some(&crate::Amount::new(dec!(650_000), "AUD"))
        );
        assert!(matches!(
            acct.depreciation_policy(),
            Some(DepreciationPolicy::StraightLine { .. })
        ));
    }

    #[test]
    fn account_dates_default_to_none() {
        let account = Account::builder()
            .name("Checking")
            .account_type(Type::Asset)
            .build();

        assert_eq!(account.opened_on(), None);
        assert_eq!(account.closed_on(), None);
    }

    #[test]
    fn account_dates_round_trip_through_the_builder() {
        let account = Account::builder()
            .name("Checking")
            .account_type(Type::Asset)
            .opened_on(date(2020, 1, 1))
            .closed_on(date(2024, 6, 30))
            .build();

        assert_eq!(account.opened_on(), Some(date(2020, 1, 1)));
        assert_eq!(account.closed_on(), Some(date(2024, 6, 30)));
    }

    #[test]
    fn account_dates_are_settable() {
        let mut account = Account::builder()
            .name("Checking")
            .account_type(Type::Asset)
            .build();

        account.set_opened_on(Some(date(2020, 1, 1)));
        account.set_closed_on(Some(date(2024, 6, 30)));
        assert_eq!(account.opened_on(), Some(date(2020, 1, 1)));
        assert_eq!(account.closed_on(), Some(date(2024, 6, 30)));

        account.set_closed_on(None);
        assert_eq!(account.closed_on(), None);
    }
}
