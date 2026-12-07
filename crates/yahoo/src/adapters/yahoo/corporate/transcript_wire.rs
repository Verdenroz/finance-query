//! Wire shapes of the `/xhr/transcript` response. The wrapper is camelCase but
//! the Quartr payload inside it is snake_case.

use finance_query_base::init;
use finance_query_base::models::corporate::transcript::{
    Paragraph, Sentence, SpeakerData, SpeakerMapping, Transcript, TranscriptContent,
    TranscriptData, TranscriptMetadata, Word,
};
use serde::Deserialize;

/// Top-level transcript response.
#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct TranscriptDTO {
    /// Speakers and transcript text.
    transcript_content: TranscriptContentDTO,
    /// Call metadata.
    transcript_metadata: TranscriptMetadata,
}

impl From<TranscriptDTO> for Transcript {
    fn from(d: TranscriptDTO) -> Self {
        init!(Transcript {
            transcript_content: d.transcript_content.into(),
            transcript_metadata: d.transcript_metadata,
        })
    }
}

/// Speakers plus the full transcript.
#[derive(Debug, Deserialize)]
struct TranscriptContentDTO {
    /// Quartr company id.
    company_id: i64,
    /// Event id.
    event_id: i64,
    /// Transcript format version.
    #[serde(default)]
    version: Option<String>,
    /// Speaker id to speaker details.
    #[serde(default)]
    speaker_mapping: Vec<SpeakerMappingDTO>,
    /// Paragraphs and full text.
    #[serde(default)]
    transcript: Option<TranscriptDataDTO>,
}

impl From<TranscriptContentDTO> for TranscriptContent {
    fn from(d: TranscriptContentDTO) -> Self {
        init!(TranscriptContent {
            company_id: d.company_id,
            event_id: d.event_id,
            version: d.version,
            speaker_mapping: d.speaker_mapping.into_iter().map(Into::into).collect(),
            transcript: d.transcript.map(Into::into),
        })
    }
}

/// One speaker id and their details.
#[derive(Debug, Deserialize)]
struct SpeakerMappingDTO {
    /// Speaker id referenced by paragraphs.
    speaker: i32,
    /// Speaker details.
    speaker_data: SpeakerData,
}

impl From<SpeakerMappingDTO> for SpeakerMapping {
    fn from(d: SpeakerMappingDTO) -> Self {
        init!(SpeakerMapping {
            speaker: d.speaker,
            speaker_data: d.speaker_data,
        })
    }
}

/// Full text and paragraphs.
#[derive(Debug, Deserialize)]
struct TranscriptDataDTO {
    /// Speakers in the call.
    #[serde(default)]
    number_of_speakers: i32,
    /// Full text.
    #[serde(default)]
    text: String,
    /// Paragraphs, one speaker each.
    #[serde(default)]
    paragraphs: Vec<ParagraphDTO>,
}

impl From<TranscriptDataDTO> for TranscriptData {
    fn from(d: TranscriptDataDTO) -> Self {
        init!(TranscriptData {
            number_of_speakers: d.number_of_speakers,
            text: d.text,
            paragraphs: d.paragraphs.into_iter().map(Into::into).collect(),
        })
    }
}

/// A paragraph spoken by one speaker.
#[derive(Debug, Deserialize)]
struct ParagraphDTO {
    #[serde(default)]
    speaker: i32,
    #[serde(default)]
    start: f64,
    #[serde(default)]
    end: f64,
    #[serde(default)]
    text: String,
    #[serde(default)]
    sentences: Vec<SentenceDTO>,
}

impl From<ParagraphDTO> for Paragraph {
    fn from(d: ParagraphDTO) -> Self {
        init!(Paragraph {
            speaker: d.speaker,
            start: d.start,
            end: d.end,
            text: d.text,
            sentences: d.sentences.into_iter().map(Into::into).collect(),
        })
    }
}

/// A sentence with word timings.
#[derive(Debug, Deserialize)]
struct SentenceDTO {
    #[serde(default)]
    start: f64,
    #[serde(default)]
    end: f64,
    #[serde(default)]
    text: String,
    #[serde(default)]
    words: Vec<WordDTO>,
}

impl From<SentenceDTO> for Sentence {
    fn from(d: SentenceDTO) -> Self {
        init!(Sentence {
            start: d.start,
            end: d.end,
            text: d.text,
            words: d.words.into_iter().map(Into::into).collect(),
        })
    }
}

/// A timed word.
#[derive(Debug, Deserialize)]
struct WordDTO {
    #[serde(default)]
    word: String,
    #[serde(default)]
    punctuated_word: String,
    #[serde(default)]
    start: f64,
    #[serde(default)]
    end: f64,
    #[serde(default)]
    confidence: f64,
}

impl From<WordDTO> for Word {
    fn from(d: WordDTO) -> Self {
        init!(Word {
            word: d.word,
            punctuated_word: d.punctuated_word,
            start: d.start,
            end: d.end,
            confidence: d.confidence,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_snake_case_quartr_payload() {
        let dto: TranscriptDTO = serde_json::from_str(
            r#"{
                "transcriptContent": {
                    "company_id": 4742,
                    "event_id": 369370,
                    "speaker_mapping": [{"speaker": 0, "speaker_data": {"name": "Tim Cook"}}],
                    "transcript": {
                        "number_of_speakers": 1,
                        "text": "Hi.",
                        "paragraphs": [{"speaker": 0, "sentences": [
                            {"words": [{"word": "hi", "punctuated_word": "Hi."}]}
                        ]}]
                    }
                },
                "transcriptMetadata": {"fiscalPeriod": "Q4", "fiscalYear": 2025}
            }"#,
        )
        .unwrap();
        let transcript = Transcript::from(dto);

        assert_eq!(transcript.transcript_content.company_id, 4742);
        assert_eq!(transcript.speaker_name(0), Some("Tim Cook"));
        let data = transcript.transcript_content.transcript.unwrap();
        assert_eq!(data.number_of_speakers, 1);
        assert_eq!(
            data.paragraphs[0].sentences[0].words[0].punctuated_word,
            "Hi."
        );
    }
}
