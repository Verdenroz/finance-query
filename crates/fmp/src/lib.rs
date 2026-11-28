pub use finance_query::*;

pub mod adapters {
    pub mod fmp;
    pub use finance_query::adapters::{common, keys};
    pub mod singleton {
        pub use finance_query::{provider_build_client, provider_singleton_state};
    }
}

pub mod providers {
    pub mod fmp;
    pub use finance_query::providers::*;
}

pub use adapters::fmp::{init, init_with_timeout};

pub fn builder() -> ProvidersBuilder {
    register();
    Providers::builder()
}

pub fn register() {
    finance_query::providers::register_external(Provider::Fmp, || {
        std::sync::Arc::new(providers::fmp::FmpProvider)
    });
}
