//! Custom GraphQL scalars.

use serde::{Deserialize, Serialize};

/// Integer milliseconds since the Unix epoch. GraphQL's `Int` is 32-bit and
/// overflows on epoch milliseconds, so these travel as a plain JSON number.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EpochMillis(pub i64);

async_graphql::scalar!(
    EpochMillis,
    "EpochMillis",
    "Integer milliseconds since the Unix epoch, serialized as a JSON number."
);
