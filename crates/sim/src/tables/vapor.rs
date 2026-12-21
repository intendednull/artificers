//! Compiled contacts between vapor forms and their neighbors. The six
//! density grids are transport channels. A material id selects the visible
//! form, its residue and the rules for contact with an exposed surface.
use super::{MatId, MatProps, MatTags, ReactionVerb};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[repr(u8)]
pub enum VaporChannel {
    Neutral,
    Steam,
    Fuel,
    Heavy,
    Buoyant,
    Flame,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct VaporForm {
    pub element: MatId,
    pub channel: VaporChannel,
    pub settles: Option<MatId>,
    pub cold: bool,
    pub corrosive: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct HeatResponse {
    pub verb: ReactionVerb,
    /// Exclusive density threshold for the receiving cloud.
    pub above: u16,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Condensation {
    pub surface: MatId,
    pub into: MatId,
    /// Steam spent on one successful conversion.
    pub amount: u16,
}

/// Field impulses, the CA mask and the reaction map read the same thresholds.
/// Solvers still own transport, fixed-point conversion ratios and per-tick work.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldReactions {
    /// Indexed by the Element material id. Air is bare Gas.
    pub forms: Vec<Option<VaporForm>>,
    /// Physical gas cells which a successful reaction transfers into the field.
    /// Other pixel gases (including smoke) remain on the pixel grid.
    pub products: Vec<Option<MatId>>,
    pub heating: [Option<HeatResponse>; 6],
    pub hot: u64,
    pub ignitable: u64,
    pub corrodible: u64,
    pub condensation: Option<Condensation>,
    pub flame_above: u16,
    pub ignite_above: u16,
    pub corrode_at: u16,
    pub corrode_hardness: u8,
}

/// Each field contact has one verb. The target distinguishes a surface
/// ignition from flame spreading between two clouds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FieldContact {
    Warm(HeatResponse),
    IgniteSurface,
    Condense(Condensation),
    Corrode,
}

impl FieldContact {
    pub fn verb(self) -> ReactionVerb {
        match self {
            Self::Warm(r) => r.verb,
            Self::IgniteSurface => ReactionVerb::Ignite,
            Self::Condense(_) => ReactionVerb::Chill,
            Self::Corrode => ReactionVerb::Corrode,
        }
    }
}

impl FieldReactions {
    pub const fn bit(id: MatId) -> u64 {
        if id.0 < MatId::LIMIT { 1u64 << id.0 } else { 0 }
    }

    pub fn classify_surfaces(&mut self, materials: &[MatProps]) {
        self.ignitable = 0;
        self.corrodible = 0;
        for (i, m) in materials.iter().take(usize::from(MatId::LIMIT)).enumerate() {
            if m.burn.is_some() || m.tags.contains(MatTags::EXPLOSIVE) {
                self.ignitable |= 1 << i;
            }
            if m.tags.contains(MatTags::CORRODIBLE) && m.hardness <= self.corrode_hardness {
                self.corrodible |= 1 << i;
            }
        }
    }

    pub fn form(&self, element: MatId) -> Option<VaporForm> {
        *self.forms.get(usize::from(element.0))?
    }

    pub fn product(&self, pixel: MatId) -> Option<VaporForm> {
        let id = (*self.products.get(usize::from(pixel.0))?)?;
        self.form(id)
    }

    /// Return a never-reached threshold for an inert channel.
    pub fn above(&self, channel: VaporChannel, verb: ReactionVerb) -> u16 {
        self.heating[channel as usize]
            .filter(|h| h.verb == verb)
            .map_or(u16::MAX, |h| h.above)
    }

    pub fn vapor_contact(&self, from: MatId, to: MatId) -> Option<FieldContact> {
        if self.form(from)?.channel != VaporChannel::Flame {
            return None;
        }
        self.heating[self.form(to)?.channel as usize].map(FieldContact::Warm)
    }

    pub fn surface_contact(&self, from: MatId, to: MatId) -> Option<FieldContact> {
        let v = self.form(from)?;
        let target = Self::bit(to);
        if self.hot & target != 0
            && let Some(r) = self.heating[v.channel as usize]
        {
            return Some(FieldContact::Warm(r));
        }
        if v.channel == VaporChannel::Steam
            && let Some(drop) = self.condensation
            && drop.surface == to
        {
            return Some(FieldContact::Condense(drop));
        }
        if v.channel == VaporChannel::Flame && self.ignitable & target != 0 {
            return Some(FieldContact::IgniteSurface);
        }
        if v.corrosive && self.corrodible & target != 0 {
            return Some(FieldContact::Corrode);
        }
        None
    }
}
