//! Compact integer identifiers for data-table entries.

macro_rules! id_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        // `Default` (index 0) exists so IDs can live in fixed-capacity inline
        // containers; it carries no meaning.
        #[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
        pub struct $name(pub u16);

        impl $name {
            /// The raw table index, as it was given.
            #[inline]
            pub const fn raw(self) -> u16 {
                self.0
            }

            /// The raw table index.
            #[inline]
            pub const fn index(self) -> usize {
                self.0 as usize
            }
        }
    };
}

/// An id whose `Option` is no larger than the id and compares as one number,
/// as the state holds many. It keeps its index plus one, so 0 is `None`.
macro_rules! small_option_id_type {
    ($(#[$meta:meta])* $name:ident) => {
        $(#[$meta])*
        ///
        /// An `Option` of it takes no more room than the id itself.
        #[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
        pub struct $name {
            index_plus_one: core::num::NonZeroU16,
        }

        #[doc = concat!("The [`", stringify!($name), "`](struct@", stringify!($name), ") of a raw table index.")]
        ///
        /// # Panics
        /// For `u16::MAX`, which no id has.
        #[allow(non_snake_case)] // Named and called as a tuple struct's constructor.
        #[inline(always)]
        pub const fn $name(index: u16) -> $name {
            match core::num::NonZeroU16::new(index.wrapping_add(1)) {
                Some(index_plus_one) => $name { index_plus_one },
                None => panic!("u16::MAX is no id"),
            }
        }

        impl $name {
            /// The raw table index, as it was given.
            #[inline(always)]
            pub const fn raw(self) -> u16 {
                self.index_plus_one.get() - 1
            }

            /// The raw table index.
            #[inline(always)]
            pub const fn index(self) -> usize {
                self.raw() as usize
            }
        }

        // Index 0, as the other ids' (it carries no meaning).
        impl Default for $name {
            #[inline(always)]
            fn default() -> $name {
                $name(0)
            }
        }

        // Of the index, not of how it is kept: the recorded digests of
        // states and views hash ids.
        impl core::hash::Hash for $name {
            #[inline]
            fn hash<H: core::hash::Hasher>(&self, state: &mut H) {
                self.raw().hash(state);
            }
        }

        impl core::fmt::Debug for $name {
            fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
                f.debug_tuple(stringify!($name)).field(&self.raw()).finish()
            }
        }

        const _: () = assert!(size_of::<Option<$name>>() == 2);
    };
}

id_type!(
    /// Index into [`Dex::species`](crate::Dex::species).
    SpeciesId
);
small_option_id_type!(
    /// Index into [`Dex::moves`](crate::Dex::moves).
    MoveId
);
id_type!(
    /// Index into [`Dex::abilities`](crate::Dex::abilities). `AbilityId(0)` is "No Ability".
    AbilityId
);
small_option_id_type!(
    /// Index into [`Dex::items`](crate::Dex::items).
    ItemId
);

impl AbilityId {
    /// The placeholder "no ability" entry, always at index 0.
    pub const NONE: AbilityId = AbilityId(0);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn small_option_ids_read_as_their_index() {
        for i in [0, 1, 954, u16::MAX - 1] {
            assert_eq!((MoveId(i).raw(), MoveId(i).index()), (i, usize::from(i)));
            assert_eq!(format!("{:?}", ItemId(i)), format!("ItemId({i})"));
        }
        assert_eq!((SpeciesId(7).raw(), AbilityId(7).raw()), (7, 7));
        assert!(MoveId(3) < MoveId(4) && Some(MoveId(0)) > None);
        assert_eq!(MoveId::default(), MoveId(0));
    }
}
