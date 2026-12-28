//! The corners of Swift's Codable encodings that serde's own don't match.

use std::collections::BTreeMap;
use std::fmt;
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{DeserializeOwned, Error, MapAccess, SeqAccess, Visitor};
use serde::ser::SerializeSeq;
use serde::{Deserialize, Deserializer, Serialize, Serializer};

use super::Data;

/// What an enum's case with one unlabelled value holds: `{case: {_0: value}}`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Payload<T> {
    #[serde(rename = "_0")]
    pub value: T,
}

/// An array with gaps, which a property list has as the string "$null".
pub mod gaps {
    use super::*;

    const NULL: &str = "$null";

    struct Gap<T>(Option<T>);

    impl<'de, T: DeserializeOwned> Deserialize<'de> for Gap<T> {
        fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
            struct Either<T>(PhantomData<T>);
            impl<'de, T: DeserializeOwned> Visitor<'de> for Either<T> {
                type Value = Gap<T>;
                fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                    f.write_str("a value or $null")
                }
                fn visit_str<E: Error>(self, v: &str) -> Result<Gap<T>, E> {
                    if v == NULL { Ok(Gap(None)) } else { Err(E::custom("unexpected string")) }
                }
                fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Gap<T>, A::Error> {
                    T::deserialize(MapAccessDeserializer::new(map)).map(|value| Gap(Some(value)))
                }
            }
            deserializer.deserialize_any(Either(PhantomData))
        }
    }

    pub fn serialize<S: Serializer, T: Serialize>(values: &[Option<T>], serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(values.len()))?;
        for value in values {
            match value {
                Some(value) => seq.serialize_element(value)?,
                None => seq.serialize_element(NULL)?,
            }
        }
        seq.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>, T: DeserializeOwned>(
        deserializer: D,
    ) -> Result<Vec<Option<T>>, D::Error> {
        Ok(Vec::<Gap<T>>::deserialize(deserializer)?.into_iter().map(|gap| gap.0).collect())
    }
}

/// A `[UInt8: Data]`: an array of alternate keys and values (only strings and Ints are dictionaries' keys).
pub mod pages {
    use super::*;

    pub fn serialize<S: Serializer>(pages: &BTreeMap<u8, Data>, serializer: S) -> Result<S::Ok, S::Error> {
        let mut seq = serializer.serialize_seq(Some(pages.len() * 2))?;
        for (page, data) in pages {
            seq.serialize_element(page)?;
            seq.serialize_element(data)?;
        }
        seq.end()
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<BTreeMap<u8, Data>, D::Error> {
        struct Pairs;
        impl<'de> Visitor<'de> for Pairs {
            type Value = BTreeMap<u8, Data>;
            fn expecting(&self, f: &mut fmt::Formatter) -> fmt::Result {
                f.write_str("alternate page numbers and data")
            }
            fn visit_seq<A: SeqAccess<'de>>(self, mut seq: A) -> Result<Self::Value, A::Error> {
                let mut pages = BTreeMap::new();
                while let Some(page) = seq.next_element::<u8>()? {
                    let data =
                        seq.next_element::<Data>()?.ok_or_else(|| A::Error::custom("a page without its data"))?;
                    pages.insert(page, data);
                }
                Ok(pages)
            }
        }
        deserializer.deserialize_seq(Pairs)
    }
}

/// Reads an optional field of something in an array with `gaps`, where serde's own way of reading one isn't available: with
/// `#[serde(default, deserialize_with = "present")]`.
pub fn present<'de, D: Deserializer<'de>, T: Deserialize<'de>>(deserializer: D) -> Result<Option<T>, D::Error> {
    T::deserialize(deserializer).map(Some)
}
