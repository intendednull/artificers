//! Memory-budgeted `serde` deserializer adapter for the untrusted `.artreplay` body (M1).
//!
//! `postcard` builds the whole [`ReplayFile`](super::ReplayFile) before the §5 structural caps run,
//! and a `LogEntry` that is ~112 bytes in memory can be 3 bytes on the wire, so a hostile 4 MiB
//! file could make the decoder allocate well over 100 MiB before it was rejected. This adapter
//! wraps any [`Deserializer`] and charges a [`Budget`] for what the decoded value will occupy on
//! the heap, failing the decode as soon as the budget is spent. It changes no wire format and no
//! `Deserialize` impl: the replay-file decoder is its only user; the live lockstep wire still
//! decodes through plain `postcard`.
//!
//! # What is charged
//!
//! * **Length-prefixed sequences** (`deserialize_seq`: every `Vec`): the slot capacity a `Vec`
//!   reserves while growing, modelled as std's doubling from its minimum non-zero capacity
//!   (8 slots for 1-byte elements, 4 up to 1 KiB, else 1). The adapter reports no
//!   `size_hint`, so serde's `Vec` visitor starts empty and grows by doubling exactly as modelled
//!   and can never pre-allocate from a hostile length prefix. Zero-sized elements charge 1 byte
//!   each so a huge declared length cannot spin the decoder for free.
//! * **Boxed values.** A `Box<T>` is invisible to a deserializer (it just decodes `T`), so each
//!   value is decoded knowing how many of its bytes the parent already accounted for (`covered`:
//!   the `size_of` of the value its seed produces, e.g. 8 for a `Box<SeatStart>` field or 112 for
//!   a `LogEntry` slot). When a struct/tuple/variant's fields add up to more than that, the excess
//!   is heap and is charged. Inline data is never counted twice (the fields of an inline value sum
//!   to at most its size), while `Ctl::SeatJoined { start: Box<SeatStart> }` is charged its
//!   `SeatStart`. (The 24-byte header of a `Vec`/`String` boxed directly is not counted.)
//! * **Map entries**: `size_of` key + value (no replay type has a map today).
//! * **Strings and byte buffers**: their length.
//!
//! A charge is taken once the element has been decoded and before it is handed to the visitor
//! (so before the collection grows to hold it); nested values charge while they decode.

use core::cell::Cell;
use core::fmt;
use core::mem::size_of;

use serde::de::{
    self, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor,
};

/// A shared, decrementing byte budget. `exhausted` records that a decode failure came from the
/// budget (postcard's custom errors carry no message).
pub(super) struct Budget {
    left: Cell<usize>,
    exhausted: Cell<bool>,
}

impl Budget {
    pub(super) fn new(bytes: usize) -> Self {
        Budget {
            left: Cell::new(bytes),
            exhausted: Cell::new(false),
        }
    }

    /// Whether any charge has failed.
    pub(super) fn exhausted(&self) -> bool {
        self.exhausted.get()
    }

    pub(super) fn charge<E: de::Error>(&self, bytes: usize) -> Result<(), E> {
        match self.left.get().checked_sub(bytes) {
            Some(rest) => {
                self.left.set(rest);
                Ok(())
            }
            None => {
                self.left.set(0);
                self.exhausted.set(true);
                Err(E::custom("replay decode memory budget exceeded"))
            }
        }
    }
}

/// `std`'s minimum non-zero `Vec` capacity for an element of `elem` bytes.
const fn min_non_zero_cap(elem: usize) -> usize {
    if elem == 1 {
        8
    } else if elem <= 1024 {
        4
    } else {
        1
    }
}

/// Context threaded through every wrapper: the shared budget and how many bytes of the value
/// being decoded its parent already accounted for.
#[derive(Clone, Copy)]
struct Ctx<'b> {
    budget: &'b Budget,
    covered: usize,
}

impl<'b> Ctx<'b> {
    fn for_value<T>(self) -> Ctx<'b> {
        Ctx {
            budget: self.budget,
            covered: size_of::<T>(),
        }
    }

    fn visitor<V>(self, inner: V, mode: SeqMode) -> BudgetVisitor<'b, V> {
        BudgetVisitor {
            inner,
            ctx: self,
            mode,
        }
    }
}

/// Wraps a [`Deserializer`] so everything it (and every nested deserializer) decodes is charged
/// against a [`Budget`].
pub(super) struct BudgetDeserializer<'b, D> {
    inner: D,
    ctx: Ctx<'b>,
}

impl<'b, D> BudgetDeserializer<'b, D> {
    /// The root value is returned by value (not on the heap), so it is fully covered.
    pub(super) fn new(inner: D, budget: &'b Budget) -> Self {
        BudgetDeserializer {
            inner,
            ctx: Ctx {
                budget,
                covered: usize::MAX,
            },
        }
    }
}

/// How a wrapped `visit_seq` charges its elements.
#[derive(Clone, Copy)]
enum SeqMode {
    /// Length-prefixed collection: charge modelled `Vec` capacity.
    Collection,
    /// Fixed-arity tuple / struct / array / variant fields: charge what exceeds `covered`.
    Fields,
}

macro_rules! forward_plain {
    ($($method:ident)*) => {$(
        fn $method<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, D::Error> {
            self.inner.$method(self.ctx.visitor(visitor, SeqMode::Fields))
        }
    )*};
}

impl<'de, D: Deserializer<'de>> Deserializer<'de> for BudgetDeserializer<'_, D> {
    type Error = D::Error;

    forward_plain! {
        deserialize_any deserialize_bool
        deserialize_i8 deserialize_i16 deserialize_i32 deserialize_i64 deserialize_i128
        deserialize_u8 deserialize_u16 deserialize_u32 deserialize_u64 deserialize_u128
        deserialize_f32 deserialize_f64 deserialize_char
        deserialize_str deserialize_string deserialize_bytes deserialize_byte_buf
        deserialize_option deserialize_unit deserialize_map
        deserialize_identifier deserialize_ignored_any
    }

    fn deserialize_seq<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, D::Error> {
        self.inner
            .deserialize_seq(self.ctx.visitor(visitor, SeqMode::Collection))
    }

    fn deserialize_unit_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        self.inner
            .deserialize_unit_struct(name, self.ctx.visitor(visitor, SeqMode::Fields))
    }

    fn deserialize_newtype_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        self.inner
            .deserialize_newtype_struct(name, self.ctx.visitor(visitor, SeqMode::Fields))
    }

    fn deserialize_tuple<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        self.inner
            .deserialize_tuple(len, self.ctx.visitor(visitor, SeqMode::Fields))
    }

    fn deserialize_tuple_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        self.inner
            .deserialize_tuple_struct(name, len, self.ctx.visitor(visitor, SeqMode::Fields))
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        name: &'static str,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        self.inner
            .deserialize_struct(name, fields, self.ctx.visitor(visitor, SeqMode::Fields))
    }

    fn deserialize_enum<V: Visitor<'de>>(
        self,
        name: &'static str,
        variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, D::Error> {
        self.inner
            .deserialize_enum(name, variants, self.ctx.visitor(visitor, SeqMode::Fields))
    }

    fn is_human_readable(&self) -> bool {
        self.inner.is_human_readable()
    }
}

/// Wraps a [`DeserializeSeed`] so the value it decodes goes through a [`BudgetDeserializer`]
/// whose `covered` is the size of that value.
struct BudgetSeed<'b, S> {
    seed: S,
    ctx: Ctx<'b>,
}

impl<'de, S: DeserializeSeed<'de>> DeserializeSeed<'de> for BudgetSeed<'_, S> {
    type Value = S::Value;

    fn deserialize<D: Deserializer<'de>>(self, deserializer: D) -> Result<S::Value, D::Error> {
        self.seed.deserialize(BudgetDeserializer {
            inner: deserializer,
            ctx: self.ctx.for_value::<S::Value>(),
        })
    }
}

/// Wraps a [`Visitor`] so nested sequences, maps, enums, options and newtypes stay budgeted.
struct BudgetVisitor<'b, V> {
    inner: V,
    ctx: Ctx<'b>,
    mode: SeqMode,
}

macro_rules! forward_visit {
    ($($method:ident: $ty:ty)*) => {$(
        fn $method<E: de::Error>(self, v: $ty) -> Result<V::Value, E> {
            self.inner.$method(v)
        }
    )*};
}

impl<'de, V: Visitor<'de>> Visitor<'de> for BudgetVisitor<'_, V> {
    type Value = V::Value;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.inner.expecting(f)
    }

    forward_visit! {
        visit_bool: bool
        visit_i8: i8 visit_i16: i16 visit_i32: i32 visit_i64: i64 visit_i128: i128
        visit_u8: u8 visit_u16: u16 visit_u32: u32 visit_u64: u64 visit_u128: u128
        visit_f32: f32 visit_f64: f64 visit_char: char
    }

    fn visit_str<E: de::Error>(self, v: &str) -> Result<V::Value, E> {
        self.ctx.budget.charge(v.len())?;
        self.inner.visit_str(v)
    }

    fn visit_borrowed_str<E: de::Error>(self, v: &'de str) -> Result<V::Value, E> {
        self.ctx.budget.charge(v.len())?;
        self.inner.visit_borrowed_str(v)
    }

    fn visit_string<E: de::Error>(self, v: String) -> Result<V::Value, E> {
        self.ctx.budget.charge(v.len())?;
        self.inner.visit_string(v)
    }

    fn visit_bytes<E: de::Error>(self, v: &[u8]) -> Result<V::Value, E> {
        self.ctx.budget.charge(v.len())?;
        self.inner.visit_bytes(v)
    }

    fn visit_borrowed_bytes<E: de::Error>(self, v: &'de [u8]) -> Result<V::Value, E> {
        self.ctx.budget.charge(v.len())?;
        self.inner.visit_borrowed_bytes(v)
    }

    fn visit_byte_buf<E: de::Error>(self, v: Vec<u8>) -> Result<V::Value, E> {
        self.ctx.budget.charge(v.len())?;
        self.inner.visit_byte_buf(v)
    }

    fn visit_none<E: de::Error>(self) -> Result<V::Value, E> {
        self.inner.visit_none()
    }

    fn visit_some<D: Deserializer<'de>>(self, deserializer: D) -> Result<V::Value, D::Error> {
        self.inner.visit_some(BudgetDeserializer {
            inner: deserializer,
            ctx: self.ctx,
        })
    }

    fn visit_unit<E: de::Error>(self) -> Result<V::Value, E> {
        self.inner.visit_unit()
    }

    fn visit_newtype_struct<D: Deserializer<'de>>(
        self,
        deserializer: D,
    ) -> Result<V::Value, D::Error> {
        self.inner.visit_newtype_struct(BudgetDeserializer {
            inner: deserializer,
            ctx: self.ctx,
        })
    }

    fn visit_seq<A: SeqAccess<'de>>(self, seq: A) -> Result<V::Value, A::Error> {
        self.inner.visit_seq(BudgetSeq {
            inner: seq,
            ctx: self.ctx,
            mode: self.mode,
            len: 0,
            reserved: 0,
            field_bytes: 0,
        })
    }

    fn visit_map<A: MapAccess<'de>>(self, map: A) -> Result<V::Value, A::Error> {
        self.inner.visit_map(BudgetMap {
            inner: map,
            ctx: self.ctx,
        })
    }

    fn visit_enum<A: EnumAccess<'de>>(self, data: A) -> Result<V::Value, A::Error> {
        self.inner.visit_enum(BudgetEnum {
            inner: data,
            ctx: self.ctx,
        })
    }
}

struct BudgetSeq<'b, A> {
    inner: A,
    ctx: Ctx<'b>,
    mode: SeqMode,
    /// Elements produced so far.
    len: usize,
    /// Slots already charged (modelled `Vec` capacity; [`SeqMode::Collection`] only).
    reserved: usize,
    /// Sum of field sizes so far ([`SeqMode::Fields`] only).
    field_bytes: usize,
}

impl<'de, A: SeqAccess<'de>> SeqAccess<'de> for BudgetSeq<'_, A> {
    type Error = A::Error;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, A::Error> {
        let ctx = self.ctx;
        let Some(value) = self.inner.next_element_seed(BudgetSeed { seed, ctx })? else {
            return Ok(None);
        };
        let elem = size_of::<T::Value>();
        let budget = ctx.budget;
        match self.mode {
            SeqMode::Fields => {
                // Only the part of the fields beyond what the parent covered is new heap.
                let before = self.field_bytes;
                self.field_bytes = before.saturating_add(elem);
                budget.charge(self.field_bytes.saturating_sub(before.max(ctx.covered)))?;
            }
            SeqMode::Collection if elem == 0 => budget.charge(1)?,
            SeqMode::Collection => {
                if self.len >= self.reserved {
                    let grown = self
                        .reserved
                        .saturating_mul(2)
                        .max(min_non_zero_cap(elem))
                        .max(self.len.saturating_add(1));
                    budget.charge((grown - self.reserved).saturating_mul(elem))?;
                    self.reserved = grown;
                }
            }
        }
        self.len = self.len.saturating_add(1);
        Ok(Some(value))
    }

    /// Never forwards the wire's declared length: collections start empty and grow under the
    /// capacity model above instead of pre-allocating from a hostile prefix.
    fn size_hint(&self) -> Option<usize> {
        None
    }
}

struct BudgetMap<'b, A> {
    inner: A,
    ctx: Ctx<'b>,
}

impl<'de, A: MapAccess<'de>> MapAccess<'de> for BudgetMap<'_, A> {
    type Error = A::Error;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, A::Error> {
        let ctx = self.ctx;
        let key = self.inner.next_key_seed(BudgetSeed { seed, ctx })?;
        if key.is_some() {
            ctx.budget.charge(size_of::<K::Value>().max(1))?;
        }
        Ok(key)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(&mut self, seed: V) -> Result<V::Value, A::Error> {
        let ctx = self.ctx;
        let value = self.inner.next_value_seed(BudgetSeed { seed, ctx })?;
        ctx.budget.charge(size_of::<V::Value>().max(1))?;
        Ok(value)
    }

    fn size_hint(&self) -> Option<usize> {
        None
    }
}

struct BudgetEnum<'b, A> {
    inner: A,
    ctx: Ctx<'b>,
}

impl<'de, 'b, A: EnumAccess<'de>> EnumAccess<'de> for BudgetEnum<'b, A> {
    type Error = A::Error;
    type Variant = BudgetVariant<'b, A::Variant>;

    fn variant_seed<S: DeserializeSeed<'de>>(
        self,
        seed: S,
    ) -> Result<(S::Value, Self::Variant), A::Error> {
        // The variant tag is an integer identifier; only the payload can allocate.
        let (tag, variant) = self.inner.variant_seed(seed)?;
        Ok((
            tag,
            BudgetVariant {
                inner: variant,
                ctx: self.ctx,
            },
        ))
    }
}

struct BudgetVariant<'b, A> {
    inner: A,
    ctx: Ctx<'b>,
}

impl<'de, A: VariantAccess<'de>> VariantAccess<'de> for BudgetVariant<'_, A> {
    type Error = A::Error;

    fn unit_variant(self) -> Result<(), A::Error> {
        self.inner.unit_variant()
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(self, seed: T) -> Result<T::Value, A::Error> {
        let ctx = self.ctx;
        let value = self.inner.newtype_variant_seed(BudgetSeed { seed, ctx })?;
        // A one-field variant: only a payload larger than the enum's covered bytes is heap.
        ctx.budget
            .charge(size_of::<T::Value>().saturating_sub(ctx.covered))?;
        Ok(value)
    }

    fn tuple_variant<V: Visitor<'de>>(self, len: usize, visitor: V) -> Result<V::Value, A::Error> {
        self.inner
            .tuple_variant(len, self.ctx.visitor(visitor, SeqMode::Fields))
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, A::Error> {
        self.inner
            .struct_variant(fields, self.ctx.visitor(visitor, SeqMode::Fields))
    }
}
