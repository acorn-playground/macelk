/// Has an enum of small numbers saved as its raw value, as Swift's `RawRepresentable` enums are:
/// `raw_enum!(Parity: u8 { None = 0, Even = 1, Odd = 2 })`.
macro_rules! raw_enum {
    ($(#[$meta:meta])* $vis:vis enum $name:ident: $raw:ty { $($(#[$case_meta:meta])* $case:ident = $value:expr),+ $(,)? }) => {
        $(#[$meta])*
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[repr($raw)]
        $vis enum $name { $($(#[$case_meta])* $case = $value),+ }

        impl $name {
            #[allow(dead_code)]
            pub const ALL: &'static [$name] = &[$($name::$case),+];

            pub fn from_raw(raw: $raw) -> Option<Self> {
                match raw {
                    $(x if x == $value => Some($name::$case),)+
                    _ => None,
                }
            }
        }

        impl serde::Serialize for $name {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
                (*self as $raw).serialize(serializer)
            }
        }

        impl<'de> serde::Deserialize<'de> for $name {
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                let raw = <$raw>::deserialize(deserializer)?;
                $name::from_raw(raw).ok_or_else(|| {
                    serde::de::Error::custom(format!("no {} is {raw}", stringify!($name)))
                })
            }
        }
    };
}
pub(crate) use raw_enum;
