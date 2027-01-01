//! Wire shapes of the `/xhr/transcript` response. The wrapper is camelCase but
//! the Quartr payload inside it is snake_case.

use finance_query_base::init;
use finance_query_base::models::corporate::earnings_transcript::{
    EarningsTranscript, TranscriptParagraph,
};
use finance_query_base::support::common::dates::epoch_day_of;
use serde::Deserialize;
use std::collections::HashMap;

/// Top-level transcript response.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TranscriptDTO {
    /// Speakers and transcript text.
    transcript_content: TranscriptContentDTO,
    /// Call metadata.
    transcript_metadata: TranscriptMetadataDTO,
}

impl TranscriptDTO {
    pub(super) fn into_transcript(self, symbol: &str, url: Option<String>) -> EarningsTranscript {
        let speakers: HashMap<i32, SpeakerDataDTO> = self
            .transcript_content
            .speaker_mapping
            .into_iter()
            .map(|m| (m.speaker, m.speaker_data))
            .collect();
        let data = self.transcript_content.transcript.unwrap_or_default();
        let paragraphs = data
            .paragraphs
            .into_iter()
            .map(|p| {
                let speaker = speakers.get(&p.speaker);
                init!(TranscriptParagraph {
                    speaker: speaker.and_then(|s| s.name.clone()),
                    role: speaker.and_then(|s| s.role.clone()),
                    company: speaker.and_then(|s| s.company.clone()),
                    start: p.start,
                    end: p.end,
                    text: p.text,
                })
            })
            .collect();
        let meta = self.transcript_metadata;
        init!(EarningsTranscript {
            symbol: Some(symbol.to_string()),
            quarter: meta.fiscal_period.parse().ok(),
            year: Some(meta.fiscal_year).filter(|&y| y != 0),
            date: epoch_day_of(meta.date).filter(|_| meta.date != 0),
            title: Some(meta.title).filter(|t| !t.is_empty()),
            url,
            text: data.text,
            paragraphs,
        })
    }
}

/// Speakers plus the full transcript.
#[derive(Debug, Deserialize)]
struct TranscriptContentDTO {
    /// Speaker id to speaker details.
    #[serde(default)]
    speaker_mapping: Vec<SpeakerMappingDTO>,
    /// Paragraphs and full text.
    #[serde(default)]
    transcript: Option<TranscriptDataDTO>,
}

/// One speaker id and their details.
#[derive(Debug, Deserialize)]
struct SpeakerMappingDTO {
    /// Speaker id referenced by paragraphs.
    speaker: i32,
    /// Speaker details.
    speaker_data: SpeakerDataDTO,
}

/// A speaker's name, role and company.
#[derive(Debug, Deserialize)]
struct SpeakerDataDTO {
    #[serde(default)]
    company: Option<String>,
    #[serde(default, deserialize_with = "non_empty")]
    name: Option<String>,
    #[serde(default)]
    role: Option<String>,
}

fn non_empty<'de, D: serde::Deserializer<'de>>(d: D) -> Result<Option<String>, D::Error> {
    Ok(Option::<String>::deserialize(d)?.filter(|s| !s.is_empty()))
}

/// Full text and paragraphs.
#[derive(Debug, Default, Deserialize)]
struct TranscriptDataDTO {
    /// Full text.
    #[serde(default)]
    text: String,
    /// Paragraphs, one speaker each.
    #[serde(default)]
    paragraphs: Vec<ParagraphDTO>,
}

/// A paragraph spoken by one speaker.
#[derive(Debug, Deserialize)]
struct ParagraphDTO {
    #[serde(default)]
    speaker: i32,
    start: Option<f64>,
    end: Option<f64>,
    #[serde(default)]
    text: String,
}

/// Call metadata.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TranscriptMetadataDTO {
    /// Call date, Unix seconds.
    #[serde(default)]
    date: i64,
    /// Fiscal period such as "Q4".
    #[serde(default)]
    fiscal_period: String,
    #[serde(default)]
    fiscal_year: i32,
    /// Title such as "Q4 2025".
    #[serde(default)]
    title: String,
}

#[cfg(test)]
mod tests {
    use super::*;
    use finance_query_base::FiscalQuarter;

    #[test]
    fn maps_the_snake_case_quartr_payload_into_the_neutral_transcript() {
        let dto: TranscriptDTO = serde_json::from_str(
            r#"{
                "transcriptContent": {
                    "company_id": 4742,
                    "event_id": 369370,
                    "speaker_mapping": [
                        {"speaker": 0, "speaker_data": {"name": "Tim Cook", "role": "CEO", "company": "Apple"}}
                    ],
                    "transcript": {
                        "number_of_speakers": 1,
                        "text": "Hi.",
                        "paragraphs": [
                            {"speaker": 0, "start": 1.5, "end": 2.0, "text": "Hi."},
                            {"speaker": 7, "text": "Who?"}
                        ]
                    }
                },
                "transcriptMetadata": {
                    "date": 1761858000, "fiscalPeriod": "Q4", "fiscalYear": 2025, "title": "Q4 2025"
                }
            }"#,
        )
        .unwrap();
        let transcript = dto.into_transcript("AAPL", Some("https://example.com".into()));

        assert_eq!(transcript.symbol.as_deref(), Some("AAPL"));
        assert_eq!(transcript.quarter, Some(FiscalQuarter::Q4));
        assert_eq!(transcript.year, Some(2025));
        assert_eq!(
            transcript.date,
            chrono::NaiveDate::from_ymd_opt(2025, 10, 30)
        );
        assert_eq!(transcript.title.as_deref(), Some("Q4 2025"));
        assert_eq!(transcript.text, "Hi.");
        assert_eq!(
            transcript.paragraphs[0].speaker.as_deref(),
            Some("Tim Cook")
        );
        assert_eq!(transcript.paragraphs[0].role.as_deref(), Some("CEO"));
        assert_eq!(transcript.paragraphs[0].company.as_deref(), Some("Apple"));
        assert_eq!(transcript.paragraphs[0].start, Some(1.5));
        assert_eq!(transcript.paragraphs[1].start, None);
        assert_eq!(transcript.paragraphs[1].speaker, None);
    }

    #[test]
    fn missing_metadata_leaves_year_quarter_date_and_title_empty() {
        let dto: TranscriptDTO =
            serde_json::from_str(r#"{"transcriptContent": {}, "transcriptMetadata": {}}"#).unwrap();
        let transcript = dto.into_transcript("AAPL", None);

        assert_eq!(transcript.year, None);
        assert_eq!(transcript.quarter, None);
        assert_eq!(transcript.date, None);
        assert_eq!(transcript.title, None);
    }
}
