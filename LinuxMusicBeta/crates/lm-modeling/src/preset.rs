//! Presets over presets (docs/lm-modeling-architecture.md 3.1-3.2).
//!
//! A [`Layer`] stores only what it changes (a struct of `Option` fields) over an optional base layer. Presets are
//! `pub static` values (a `base` refers to another static); resolution walks the `base` chain at plugin build time
//! and returns a flat `Copy` block with no `Option` left. The audio thread never sees inheritance.
//!
//! The [`preset!`](crate::preset!) macro declares a component kind once: the resolved block (all concrete, `Copy`),
//! the overrides struct (all `Option`) and the root defaults that make a root layer complete.

use core::fmt::Debug;

/// Maximum length of a `base` chain, the layer itself included (checked, section 3.2).
pub const MAX_DEPTH: usize = 8;

/// A flat, fully resolved parameter block. `ROOT` holds the defaults every field starts from.
pub trait Resolved: Copy + Debug + Send + 'static {
    /// The defaults under the first layer.
    const ROOT: Self;
}

/// A struct of optional fields that can be applied over a [`Resolved`] block.
pub trait Overrides: Copy + Debug + Send + Sync + 'static {
    /// The resolved block this overrides.
    type Out: Resolved;
    /// Write every `Some` field into `out`.
    fn apply(&self, out: &mut Self::Out);
}

/// Anything that resolves to a flat block.
pub trait Resolve {
    /// The flat block.
    type Out: Copy;
    /// Resolve. Fails (never panics) when the chain is too deep or a component is malformed: the build path of a
    /// plugin turns the error into a failed load.
    fn try_resolve(&'static self) -> Result<Self::Out, PresetError>;
    /// Resolve, panicking on error. For tests only: production code uses [`Resolve::try_resolve`].
    #[cfg(test)]
    fn resolve(&'static self) -> Self::Out {
        self.try_resolve().expect("preset resolves")
    }
}

/// Why a resolution failed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresetError {
    /// The `base` chain is longer than [`MAX_DEPTH`] (or loops).
    TooDeep,
    /// A pickup setup has more pickups than [`MAX_PICKUPS`](crate::components::MAX_PICKUPS): refused, not truncated.
    TooManyPickups,
}

/// A layer of overrides over a parent. `None` fields inherit.
#[derive(Debug)]
pub struct Layer<O: Overrides> {
    /// Name, for the UI and for test messages.
    pub name: &'static str,
    /// The parent layer, if any.
    pub base: Option<&'static Layer<O>>,
    /// What this layer changes.
    pub set: O,
}

impl<O: Overrides> Layer<O> {
    /// A layer with no parent: resolved over the root defaults.
    pub const fn root(name: &'static str, set: O) -> Self {
        Self { name, base: None, set }
    }

    /// A layer over `base`.
    pub const fn over(name: &'static str, base: &'static Layer<O>, set: O) -> Self {
        Self { name, base: Some(base), set }
    }

    /// Chain length, this layer included (a root is 1). `None` if longer than [`MAX_DEPTH`].
    pub fn depth(&'static self) -> Option<usize> {
        let mut n = 1;
        let mut cur = self;
        while let Some(b) = cur.base {
            n += 1;
            if n > MAX_DEPTH {
                return None;
            }
            cur = b;
        }
        Some(n)
    }
}

impl<O: Overrides> Resolve for Layer<O> {
    type Out = O::Out;
    /// Resolves base-first over the root defaults.
    fn try_resolve(&'static self) -> Result<O::Out, PresetError> {
        let depth = self.depth().ok_or(PresetError::TooDeep)?;
        let mut chain: [Option<&'static Layer<O>>; MAX_DEPTH] = [None; MAX_DEPTH];
        let mut cur = self;
        for slot in chain.iter_mut().take(depth) {
            *slot = Some(cur);
            if let Some(b) = cur.base {
                cur = b;
            }
        }
        let mut out = <O::Out as Resolved>::ROOT;
        for layer in chain[..depth].iter().rev().flatten() {
            layer.set.apply(&mut out);
        }
        Ok(out)
    }
}

/// Declare a component kind of presets.
///
/// ```
/// use lm_modeling::preset;
/// use lm_modeling::preset::{Layer, Resolve};
///
/// preset! {
///     /// A string set.
///     pub struct Strings / StringsO {
///         /// Gauge in mm.
///         gauge_mm: f32 = 1.0,
///         /// Wound string.
///         wound: bool = false,
///     }
/// }
///
/// static BASE: Layer<StringsO> = Layer::root("base", StringsO { gauge_mm: Some(0.9), ..StringsO::NONE });
/// static FLAT: Layer<StringsO> = Layer::over("flat", &BASE, StringsO { wound: Some(true), ..StringsO::NONE });
/// let s = FLAT.try_resolve().unwrap();
/// assert_eq!((s.gauge_mm, s.wound), (0.9, true));
/// ```
///
/// generates `Strings` (the flat block), `StringsO` (every field an `Option`, with `NONE`), and the trait impls so
/// `Layer<StringsO>` resolves to `Strings`. Field types must be `Copy`.
#[macro_export]
macro_rules! preset {
    (
        $(#[$m:meta])*
        $vis:vis struct $Out:ident / $Over:ident {
            $( $(#[$fm:meta])* $f:ident : $t:ty = $d:expr ),* $(,)?
        }
    ) => {
        $(#[$m])*
        #[derive(Clone, Copy, Debug, PartialEq)]
        $vis struct $Out {
            $( $(#[$fm])* pub $f: $t, )*
        }

        #[doc = concat!("Overrides of [`", stringify!($Out), "`]: `None` inherits from the base layer.")]
        #[derive(Clone, Copy, Debug, PartialEq)]
        $vis struct $Over {
            $( $(#[$fm])* pub $f: Option<$t>, )*
        }

        impl $Over {
            /// Nothing overridden; use with struct update syntax.
            pub const NONE: Self = Self { $( $f: None, )* };
        }

        impl $crate::preset::Resolved for $Out {
            const ROOT: Self = Self { $( $f: $d, )* };
        }

        impl $crate::preset::Overrides for $Over {
            type Out = $Out;
            fn apply(&self, out: &mut $Out) {
                $( if let Some(v) = self.$f { out.$f = v; } )*
            }
        }
    };
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::preset! {
        /// A test component.
        pub struct Strings / StringsO {
            gauge_mm: f32 = 1.0,
            tension_n: f32 = 100.0,
            wound: bool = false,
            t60_s: f32 = 3.0,
        }
    }

    static ROOT: Layer<StringsO> =
        Layer::root("root", StringsO { gauge_mm: Some(0.8), tension_n: Some(80.0), ..StringsO::NONE });
    static L1: Layer<StringsO> = Layer::over("l1", &ROOT, StringsO { wound: Some(true), ..StringsO::NONE });
    static L2: Layer<StringsO> =
        Layer::over("l2", &L1, StringsO { tension_n: Some(90.0), t60_s: Some(5.0), ..StringsO::NONE });
    static L3: Layer<StringsO> = Layer::over("l3", &L2, StringsO { gauge_mm: Some(1.2), ..StringsO::NONE });
    static EMPTY: Layer<StringsO> = Layer::root("empty", StringsO::NONE);

    #[test]
    fn a_root_without_overrides_gives_the_defaults() {
        let s = EMPTY.resolve();
        assert_eq!(s, <Strings as Resolved>::ROOT);
        assert_eq!((s.gauge_mm, s.tension_n, s.wound, s.t60_s), (1.0, 100.0, false, 3.0));
    }

    #[test]
    fn a_root_layer_overrides_the_defaults() {
        let s = ROOT.resolve();
        assert_eq!((s.gauge_mm, s.tension_n, s.wound, s.t60_s), (0.8, 80.0, false, 3.0));
    }

    #[test]
    fn overrides_win_and_untouched_fields_inherit() {
        let s = L1.resolve();
        assert_eq!((s.gauge_mm, s.tension_n, s.wound, s.t60_s), (0.8, 80.0, true, 3.0));
    }

    #[test]
    fn multi_level_chain_resolves_base_first() {
        assert_eq!(L3.depth(), Some(4));
        let s = L3.resolve();
        // gauge from l3, tension from l2 (over root's 80), wound from l1, t60 from l2
        assert_eq!((s.gauge_mm, s.tension_n, s.wound, s.t60_s), (1.2, 90.0, true, 5.0));
        // resolving a base does not see the later layers
        assert_eq!(L2.resolve().gauge_mm, 0.8);
    }

    #[test]
    fn fixing_a_base_improves_everything_built_on_it() {
        // two variations of the same base share its values by construction
        static VAR_A: Layer<StringsO> = Layer::over("a", &ROOT, StringsO { wound: Some(true), ..StringsO::NONE });
        static VAR_B: Layer<StringsO> = Layer::over("b", &ROOT, StringsO { t60_s: Some(9.0), ..StringsO::NONE });
        assert_eq!(VAR_A.resolve().tension_n, ROOT.resolve().tension_n);
        assert_eq!(VAR_B.resolve().tension_n, ROOT.resolve().tension_n);
    }

    #[test]
    fn depth_limit_is_enforced() {
        static D1: Layer<StringsO> = Layer::root("d1", StringsO::NONE);
        static D2: Layer<StringsO> = Layer::over("d2", &D1, StringsO::NONE);
        static D3: Layer<StringsO> = Layer::over("d3", &D2, StringsO::NONE);
        static D4: Layer<StringsO> = Layer::over("d4", &D3, StringsO::NONE);
        static D5: Layer<StringsO> = Layer::over("d5", &D4, StringsO::NONE);
        static D6: Layer<StringsO> = Layer::over("d6", &D5, StringsO::NONE);
        static D7: Layer<StringsO> = Layer::over("d7", &D6, StringsO::NONE);
        static D8: Layer<StringsO> = Layer::over("d8", &D7, StringsO { wound: Some(true), ..StringsO::NONE });
        static D9: Layer<StringsO> = Layer::over("d9", &D8, StringsO::NONE);
        assert_eq!(D8.depth(), Some(MAX_DEPTH));
        assert!(D8.try_resolve().unwrap().wound);
        assert_eq!(D9.depth(), None);
        assert_eq!(D9.try_resolve(), Err(PresetError::TooDeep));
    }

    #[test]
    fn resolved_block_is_plain_copy_data() {
        fn is_copy<T: Copy + Send + 'static>() {}
        is_copy::<Strings>();
        is_copy::<StringsO>();
        let a = L3.resolve();
        let b = a;
        assert_eq!(a, b);
        assert_eq!(L3.name, "l3");
    }
}
