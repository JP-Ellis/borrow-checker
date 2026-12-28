//! The rule for a currency code a client types: it names a registered currency,
//! and the registered spelling is what gets stored.

use bc_api::BcError;

/// What to do about a currency that is not registered.
pub(crate) const CREATE_FIRST: &str = "create it first, in the currency settings or with \
                                       `borrow-checker commodity create`";

/// The registered currencies, read once per command.
#[derive(Debug)]
pub(crate) struct Currencies(bc_core::CommodityResolver);

impl From<bc_core::CommodityResolver> for Currencies {
    fn from(registry: bc_core::CommodityResolver) -> Self {
        Self(registry)
    }
}

impl Currencies {
    /// Reads the registry.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Internal`] if the registry cannot be read.
    pub(crate) async fn load(commodities: &bc_core::CommodityService) -> Result<Self, BcError> {
        Ok(bc_core::CommodityResolver::load(commodities).await?.into())
    }

    /// Returns the registered spelling of `typed`, whatever its case and the
    /// spaces around it, or `None` when no code matches.
    #[must_use = "returns the registered code and changes nothing"]
    pub(crate) fn find(&self, typed: &str) -> Option<&str> {
        self.0.resolve_code(typed.trim())
    }

    /// Returns the registered code of the currency `marker` names, by its code
    /// in any case, or by its exact symbol or alias.
    ///
    /// For a command that stores nothing. A stored code goes through
    /// [`Self::registered`].
    #[must_use = "returns the registered code and changes nothing"]
    pub(crate) fn marked(&self, marker: &str) -> Option<&str> {
        self.0.resolve(&bc_models::CommodityCode::new(marker))
    }

    /// Returns the registered spelling of `typed`, for a command that stores
    /// it.
    ///
    /// # Errors
    ///
    /// Returns [`BcError::Validation`] for a blank code, or naming a code that
    /// is not registered.
    pub(crate) fn registered(&self, typed: &str) -> Result<&str, BcError> {
        let code = typed.trim();
        if code.is_empty() {
            return Err(BcError::Validation("the currency code is blank".to_owned()));
        }
        self.find(code).ok_or_else(|| {
            BcError::Validation(format!("currency '{code}' does not exist; {CREATE_FIRST}"))
        })
    }

    /// Rewrites the code of `amount` to its registered spelling.
    ///
    /// # Errors
    ///
    /// As for [`Self::registered`].
    pub(crate) fn settle(&self, amount: &mut bc_api::Amount) -> Result<(), BcError> {
        self.registered(&amount.currency_code)?
            .clone_into(&mut amount.currency_code);
        Ok(())
    }
}

#[cfg(test)]
#[cfg_attr(coverage_nightly, coverage(off))]
mod tests {
    use bc_models::Commodity;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::Currencies;

    #[rstest]
    #[case::exact("AUD", Ok("AUD"))]
    #[case::lower_case("aud", Ok("AUD"))]
    #[case::spaces_around(" AUD ", Ok("AUD"))]
    #[case::registered_in_mixed_case("GOLDOZ", Ok("GoldOz"))]
    #[case::unregistered(" xyz ", Err("currency 'xyz' does not exist"))]
    #[case::symbol("A$", Err("currency 'A$' does not exist"))]
    #[case::alias("Aussie", Err("currency 'Aussie' does not exist"))]
    #[case::blank(" ", Err("the currency code is blank"))]
    fn a_typed_code_names_a_registered_currency(
        #[case] typed: &str,
        #[case] expected: Result<&str, &str>,
    ) {
        let registry = [
            Commodity::builder()
                .code("AUD")
                .symbol("A$")
                .aliases(vec!["Aussie".to_owned()])
                .decimals(2)
                .build(),
            Commodity::builder().code("GoldOz").decimals(4).build(),
        ];
        let currencies = Currencies::from(bc_core::CommodityResolver::from_commodities(&registry));

        match (currencies.registered(typed), expected) {
            (Err(refused), Err(problem)) => {
                assert!(refused.to_string().contains(problem), "got: {refused}");
            }
            (found, wanted) => assert_eq!(found.ok(), wanted.ok()),
        }
    }
}
