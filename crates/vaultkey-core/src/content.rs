//! Şifrelenmeden önceki kasa içeriği (şema 1, JSON).

use std::collections::HashSet;
use std::fmt;
use std::io::{self, Write};
use std::marker::PhantomData;

use serde::de::value::MapAccessDeserializer;
use serde::de::{DeserializeOwned, MapAccess, Visitor};
use serde::{Deserialize, Deserializer, Serialize};
use zeroize::Zeroizing;

use crate::Error;
use crate::crypto::{self, TAG_LEN};
use crate::format::MAX_PLAINTEXT_LEN;

const SCHEMA: u32 = 1;
const MAX_ENTRIES: usize = 10_000;
const MAX_TAGS: usize = 32;

/// Silinen metin: düşürülünce veya yerine yenisi atanınca bellekten temizlenir.
/// Yerinde büyütmeyin (`push`), yenisini atayın; büyüyen tampon eski kopyayı silmez.
/// Tek başına `Serialize`'dır; sır döndüren her komut ayrıca incelenmelidir.
pub type SecretText = Zeroizing<String>;

/// Bilerek `Serialize` değildir: yanlışlıkla arayüze gönderilemez.
#[derive(Clone, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub title: SecretText,
    pub username: SecretText,
    pub password: SecretText,
    pub website: SecretText,
    pub notes: SecretText,
    pub tags: Vec<SecretText>,
    pub created_at: u64,
    pub updated_at: u64,
}

/// Yalnızca şifrelenecek JSON'u okumak için.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct EntryIn {
    id: String,
    title: SecretText,
    username: SecretText,
    password: SecretText,
    website: SecretText,
    notes: SecretText,
    tags: Vec<SecretText>,
    created_at: u64,
    updated_at: u64,
}

/// Yalnızca şifrelenecek JSON'u yazmak için.
#[derive(Serialize)]
struct EntryOut<'a> {
    id: &'a str,
    title: &'a str,
    username: &'a str,
    password: &'a str,
    website: &'a str,
    notes: &'a str,
    tags: &'a [SecretText],
    created_at: u64,
    updated_at: u64,
}

impl From<EntryIn> for Entry {
    fn from(e: EntryIn) -> Self {
        Self {
            id: e.id,
            title: e.title,
            username: e.username,
            password: e.password,
            website: e.website,
            notes: e.notes,
            tags: e.tags,
            created_at: e.created_at,
            updated_at: e.updated_at,
        }
    }
}

impl<'a> From<&'a Entry> for EntryOut<'a> {
    fn from(e: &'a Entry) -> Self {
        Self {
            id: &e.id,
            title: &e.title,
            username: &e.username,
            password: &e.password,
            website: &e.website,
            notes: &e.notes,
            tags: &e.tags,
            created_at: e.created_at,
            updated_at: e.updated_at,
        }
    }
}

impl fmt::Debug for Entry {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Entry(gizli)")
    }
}

pub fn new_entry_id() -> Result<String, Error> {
    let bytes: [u8; 16] = crypto::random()?;
    Ok(bytes.iter().map(|b| format!("{b:02x}")).collect())
}

impl Entry {
    fn is_valid(&self) -> bool {
        self.id.len() == 32
            && self
                .id
                .bytes()
                .all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            && (1..=512).contains(&self.title.len())
            && self.username.len() <= 512
            && self.password.len() <= 4096
            && self.website.len() <= 2048
            && self.notes.len() <= 65_536
            && self.tags.len() <= MAX_TAGS
            && self.tags.iter().all(|t| (1..=64).contains(&t.len()))
    }
}

/// serde struct'ları JSON dizisinden de okuyabilir; yalnızca nesneye izin verir.
struct ObjectOnly<T>(T);

impl<'de, T: DeserializeOwned> Deserialize<'de> for ObjectOnly<T> {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        struct MapVisitor<T>(PhantomData<T>);
        impl<'de, T: DeserializeOwned> Visitor<'de> for MapVisitor<T> {
            type Value = ObjectOnly<T>;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("nesne")
            }
            fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<Self::Value, A::Error> {
                T::deserialize(MapAccessDeserializer::new(map)).map(ObjectOnly)
            }
        }
        deserializer.deserialize_map(MapVisitor(PhantomData))
    }
}

#[derive(Deserialize)]
struct SchemaOnly {
    schema: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ContentIn {
    #[serde(rename = "schema")]
    _schema: u32,
    saved_at: u64,
    entries: Vec<ObjectOnly<EntryIn>>,
}

#[derive(Serialize)]
struct ContentOut<'a> {
    schema: u32,
    saved_at: u64,
    entries: Vec<EntryOut<'a>>,
}

pub struct Content {
    pub saved_at: u64,
    pub entries: Vec<Entry>,
}

impl Content {
    pub fn decode(plaintext: &[u8]) -> Result<Self, Error> {
        // Her zaman iki yuvaya göre sınır: açılan her kasa yeniden kaydedilebilmeli.
        if plaintext.len() > MAX_PLAINTEXT_LEN {
            return Err(Error::Corrupt);
        }
        // serde_json hataları içerik taşıyabilir; bilerek atılır.
        let ObjectOnly(SchemaOnly { schema }) =
            serde_json::from_slice(plaintext).map_err(|_| Error::Corrupt)?;
        match schema {
            SCHEMA => {}
            0 => return Err(Error::Corrupt),
            _ => return Err(Error::NewerContentSchema),
        }
        let ObjectOnly(raw) = serde_json::from_slice::<ObjectOnly<ContentIn>>(plaintext)
            .map_err(|_| Error::Corrupt)?;
        let content = Self {
            saved_at: raw.saved_at,
            entries: raw.entries.into_iter().map(|e| e.0.into()).collect(),
        };
        validate(&content.entries).map_err(|_| Error::Corrupt)?;
        Ok(content)
    }

    /// Sonunda AEAD etiketi için yer ayrılmış tek tampon döndürür.
    pub fn encode(&self) -> Result<Zeroizing<Vec<u8>>, Error> {
        validate(&self.entries)?;
        let out = ContentOut {
            schema: SCHEMA,
            saved_at: self.saved_at,
            entries: self.entries.iter().map(EntryOut::from).collect(),
        };
        let mut counter = Counter(0);
        serde_json::to_writer(&mut counter, &out).map_err(|_| Error::Internal)?;
        if counter.0 > MAX_PLAINTEXT_LEN {
            return Err(Error::VaultFull);
        }
        let mut buffer = Zeroizing::new(Vec::new());
        buffer
            .try_reserve_exact(counter.0 + TAG_LEN)
            .map_err(|_| Error::OutOfMemory)?;
        serde_json::to_writer(&mut *buffer, &out).map_err(|_| Error::Internal)?;
        Ok(buffer)
    }
}

fn validate(entries: &[Entry]) -> Result<(), Error> {
    if entries.len() > MAX_ENTRIES {
        return Err(Error::VaultFull);
    }
    let mut ids = HashSet::with_capacity(entries.len());
    if entries.iter().all(|e| e.is_valid() && ids.insert(&e.id)) {
        Ok(())
    } else {
        Err(Error::InvalidEntry)
    }
}

struct Counter(usize);

impl Write for Counter {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.0 += buf.len();
        Ok(buf.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    const ENTRY: &str = r#"{"id":"00000000000000000000000000000001","title":"Örnek","username":"u","password":"sentetik","website":"","notes":"a\nb","tags":["x"],"created_at":1,"updated_at":2}"#;

    fn doc(schema: &str, entries: &str) -> String {
        format!(r#"{{"schema":{schema},"saved_at":5,"entries":[{entries}]}}"#)
    }

    fn decode(json: &str) -> Result<Content, Error> {
        Content::decode(json.as_bytes())
    }

    #[test]
    fn round_trip_with_room_for_tag() {
        let json = doc("1", ENTRY);
        let encoded = decode(&json).unwrap().encode().unwrap();
        assert_eq!(encoded.as_slice(), json.as_bytes());
        assert!(encoded.capacity() >= encoded.len() + TAG_LEN);
    }

    #[test]
    fn rejects_malformed_content() {
        let array = r#"["00000000000000000000000000000001","t","","","","",[],1,2]"#;
        for bad in [
            doc("0", ""),
            doc("1", &format!("{ENTRY},{ENTRY}")),
            doc("1", array),
            doc("1", &ENTRY.replace(r#""notes""#, r#""extra":1,"notes""#)),
            doc("1", &ENTRY.replace(r#""notes""#, r#""title":"b","notes""#)),
            doc("1", &ENTRY.replace("Örnek", "")),
            doc("1", &ENTRY.replace("0001\"", "000A\"")),
            doc("1", &ENTRY.replace(r#""created_at":1,"#, "")),
            doc("1", "") + "x",
            "[1,5,[]]".into(),
            String::new(),
        ] {
            assert_eq!(decode(&bad).map(|_| ()), Err(Error::Corrupt), "{bad}");
        }
        assert_eq!(
            decode(&doc("2", "{}")).map(|_| ()),
            Err(Error::NewerContentSchema)
        );
    }

    #[test]
    fn field_limits_are_exact() {
        type Set = fn(&mut Entry, usize);
        let cases: [(usize, Set); 7] = [
            (512, |e, n| e.title = "x".repeat(n).into()),
            (512, |e, n| e.username = "x".repeat(n).into()),
            (4096, |e, n| e.password = "x".repeat(n).into()),
            (2048, |e, n| e.website = "x".repeat(n).into()),
            (65_536, |e, n| e.notes = "x".repeat(n).into()),
            (64, |e, n| e.tags = vec!["x".repeat(n).into()]),
            (32, |e, n| e.tags = vec!["x".to_string().into(); n]),
        ];
        for (i, (limit, set)) in cases.into_iter().enumerate() {
            let mut content = decode(&doc("1", ENTRY)).unwrap();
            set(&mut content.entries[0], limit);
            assert!(content.encode().is_ok(), "alan {i}");
            set(&mut content.entries[0], limit + 1);
            assert_eq!(
                content.encode().map(|_| ()),
                Err(Error::InvalidEntry),
                "alan {i}"
            );
        }
    }

    #[test]
    fn entry_count_limit_is_exact() {
        let base = decode(&doc("1", ENTRY)).unwrap().entries.remove(0);
        let mut content = Content {
            saved_at: 1,
            entries: (0..MAX_ENTRIES)
                .map(|i| Entry {
                    id: format!("{i:032x}"),
                    ..base.clone()
                })
                .collect(),
        };
        assert!(content.encode().is_ok());
        content.entries.push(Entry {
            id: "f".repeat(32),
            ..base
        });
        assert_eq!(content.encode().map(|_| ()), Err(Error::VaultFull));
    }

    #[test]
    fn oversized_plaintext_is_rejected_when_reading() {
        let mut json = doc("1", "").into_bytes();
        json.resize(MAX_PLAINTEXT_LEN, b' ');
        assert!(Content::decode(&json).is_ok());
        json.push(b' ');
        assert_eq!(Content::decode(&json).map(|_| ()), Err(Error::Corrupt));
    }

    #[test]
    fn debug_hides_secrets() {
        let content = decode(&doc("1", ENTRY)).unwrap();
        assert_eq!(format!("{:?}", content.entries[0]), "Entry(gizli)");
    }
}
