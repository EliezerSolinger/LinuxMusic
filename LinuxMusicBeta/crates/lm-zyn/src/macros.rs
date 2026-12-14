//! `clone_fields!`: `Clone` for a struct whose `clone_from` copies field by field into the existing buffers (a
//! derived `Clone` clones the whole value and drops the old one: it allocates). The instrument framework crossfades a
//! changed patch by `clone_from` of the sounding voices on the audio thread, so the notes' types must copy without
//! allocating (tested in `tests/engines.rs`).

macro_rules! clone_fields {
    ($t:ident { $($f:ident),* $(,)? }) => {
        impl Clone for $t {
            fn clone(&self) -> Self {
                Self { $($f: self.$f.clone()),* }
            }

            fn clone_from(&mut self, source: &Self) {
                $( self.$f.clone_from(&source.$f); )*
            }
        }
    };
}
