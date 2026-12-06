//! User-authored methodology, stored independently from model configuration.
use super::settings::user::UserSetting;
use crate::{db::Database, AppResult};
impl Database {
    pub fn investment_methodology(
        &self,
    ) -> AppResult<crate::models::methodology::InvestmentMethodology> {
        use crate::models::methodology::{InvestmentMethodology, DEFAULT_INVESTMENT_METHODOLOGY};
        Ok(InvestmentMethodology::new(
            self.user_setting(UserSetting::Methodology)?
                .unwrap_or_else(|| DEFAULT_INVESTMENT_METHODOLOGY.into()),
        ))
    }
    pub fn save_investment_methodology(
        &self,
        input: crate::models::methodology::InvestmentMethodologyInput,
    ) -> AppResult<crate::models::methodology::InvestmentMethodology> {
        input.validate()?;
        self.set_user_setting(UserSetting::Methodology, &input.prompt)?;
        self.investment_methodology()
    }
}
