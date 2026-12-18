use crate::constants::Region;

/// Search configuration options
#[derive(Debug, Clone)]
pub struct SearchOptions {
    /// Maximum number of quote results (default: 10)
    quotes_count: u32,
    /// Maximum number of news results (default: 0 = disabled)
    news_count: u32,
    /// Enable fuzzy matching for typos (default: false)
    enable_fuzzy_query: bool,
    /// Enable logo URLs in results (default: true)
    enable_logo_url: bool,
    /// Enable research reports in results (default: false)
    enable_research_reports: bool,
    /// Enable cultural assets (NFT indices) in results (default: false)
    enable_cultural_assets: bool,
    /// Recommended count (default: 5)
    recommend_count: u32,
    /// Region for language/region settings. If None, uses client default.
    region: Option<Region>,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self {
            quotes_count: 10,
            news_count: 0,
            enable_fuzzy_query: false,
            enable_logo_url: true,
            enable_research_reports: false,
            enable_cultural_assets: false,
            recommend_count: 5,
            region: None,
        }
    }
}

impl SearchOptions {
    /// Create new search options with defaults
    pub fn new() -> Self {
        Self::default()
    }

    /// Set maximum quote results
    pub fn quotes_count(mut self, count: u32) -> Self {
        self.quotes_count = count;
        self
    }

    /// Set maximum news results
    pub fn news_count(mut self, count: u32) -> Self {
        self.news_count = count;
        self
    }

    /// Enable or disable fuzzy query matching
    pub fn enable_fuzzy_query(mut self, enable: bool) -> Self {
        self.enable_fuzzy_query = enable;
        self
    }

    /// Enable or disable logo URLs
    pub fn enable_logo_url(mut self, enable: bool) -> Self {
        self.enable_logo_url = enable;
        self
    }

    /// Enable or disable research reports
    pub fn enable_research_reports(mut self, enable: bool) -> Self {
        self.enable_research_reports = enable;
        self
    }

    /// Enable or disable cultural assets (NFT indices)
    pub fn enable_cultural_assets(mut self, enable: bool) -> Self {
        self.enable_cultural_assets = enable;
        self
    }

    /// Set recommend count
    pub fn recommend_count(mut self, count: u32) -> Self {
        self.recommend_count = count;
        self
    }

    /// Set region for language settings
    pub fn region(mut self, region: Region) -> Self {
        self.region = Some(region);
        self
    }

    /// Returns the configured `quotes_count`.
    #[doc(hidden)]
    pub fn get_quotes_count(&self) -> u32 {
        self.quotes_count
    }

    /// Returns the configured `news_count`.
    #[doc(hidden)]
    pub fn get_news_count(&self) -> u32 {
        self.news_count
    }

    /// Returns the configured `enable_fuzzy_query`.
    #[doc(hidden)]
    pub fn get_enable_fuzzy_query(&self) -> bool {
        self.enable_fuzzy_query
    }

    /// Returns the configured `enable_logo_url`.
    #[doc(hidden)]
    pub fn get_enable_logo_url(&self) -> bool {
        self.enable_logo_url
    }

    /// Returns the configured `enable_research_reports`.
    #[doc(hidden)]
    pub fn get_enable_research_reports(&self) -> bool {
        self.enable_research_reports
    }

    /// Returns the configured `enable_cultural_assets`.
    #[doc(hidden)]
    pub fn get_enable_cultural_assets(&self) -> bool {
        self.enable_cultural_assets
    }

    /// Returns the configured `recommend_count`.
    #[doc(hidden)]
    pub fn get_recommend_count(&self) -> u32 {
        self.recommend_count
    }

    /// Returns the configured `region`.
    #[doc(hidden)]
    pub fn get_region(&self) -> Option<Region> {
        self.region
    }
}
