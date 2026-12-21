//! Resolve Workshop Elements, pixel by-products, and the fluid contact
//! rules together. Only the resolved integer data contributes to sim_id.
use super::{Cells, ContentError, ContentSet, Name, Phase, Property, Verb, cell, cells};
use serde::{Deserialize, Serialize};
use sim::MatId;
use sim::tables::{
    Condensation, FieldReactions, HeatResponse, MatProps, ModuleProps, VaporChannel, VaporForm,
};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vapor {
    pub element: Option<String>,
    pub family: String,
    pub label: String,
    pub color: String,
    pub channel: VaporChannel,
    #[serde(default)]
    pub products: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub settles: Option<String>,
    pub properties: Vec<String>,
    pub note: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Chill {
    surface: Name,
    vapor: Name,
    amount: u16,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Field {
    hot: Vec<Name>,
    heating: Vec<(VaporChannel, Verb, u16)>,
    flame_above: u16,
    ignite_above: u16,
    condense: Option<Chill>,
    corrode_at: u16,
    corrode_hardness: u8,
}

pub(crate) fn field_rules(
    set: &ContentSet,
    mats: &[MatProps],
    modules: &[ModuleProps],
) -> Result<FieldReactions, ContentError> {
    let err = |message| ContentError::Invalid {
        file: super::FILE.into(),
        item: "vapor contacts".into(),
        message,
    };
    let cells = cells(set, &set.elements).map_err(err)?;
    let spec = &set.elements.field;
    let mut field = FieldReactions {
        forms: vec![None; mats.len()],
        products: vec![None; mats.len()],
        flame_above: spec.flame_above,
        ignite_above: spec.ignite_above,
        corrode_at: spec.corrode_at,
        corrode_hardness: spec.corrode_hardness,
        ..Default::default()
    };
    field.classify_surfaces(mats);
    register(&cells, &mut field, modules, &set.vapors).map_err(|message| {
        ContentError::Invalid {
            file: "vapor-forms.json".into(),
            item: "profile".into(),
            message,
        }
    })?;
    spec.apply(&cells, &mut field).map_err(err)?;
    Ok(field)
}

fn register(
    cells: &Cells,
    field: &mut FieldReactions,
    modules: &[ModuleProps],
    forms: &[Vapor],
) -> Result<(), String> {
    use VaporChannel::*;
    let element = modules
        .iter()
        .find(|m| m.id == "element")
        .ok_or("missing Element card")?;
    for form in forms {
        let material = cell(
            cells,
            &Name(form.element.as_deref().unwrap_or("Air").into()),
        )?;
        let id = MatId(material.mat.id);
        material.require(
            (id == MatId::AIR && form.element.is_none() && form.channel == Neutral)
                || element.materials.contains(&id),
            "a selectable Element or uninfused Gas",
        )?;
        material.require(
            material.family() == form.family,
            "a vapor in the same family",
        )?;
        material.require(field.form(id).is_none(), "a single vapor profile")?;
        let has = |prop: &str| form.properties.iter().any(|p| p == prop);
        for (i, property) in form.properties.iter().enumerate() {
            material.require(
                matches!(
                    property.as_str(),
                    "Cold"
                        | "Buoyant"
                        | "Flammable"
                        | "Corrosive"
                        | "Conductive"
                        | "Hot"
                        | "Igniter"
                        | "Inert"
                        | "Scalding"
                        | "Rising"
                        | "Clinging"
                ) && !form.properties[..i].contains(property),
                "known, unique vapor properties",
            )?;
        }
        material.require(
            match form.channel {
                Neutral => has("Cold") || id == MatId::AIR && has("Inert"),
                Buoyant => has("Flammable") && has("Buoyant"),
                Fuel => has("Flammable"),
                Steam => has("Scalding"),
                Heavy => has("Conductive"),
                Flame => has("Hot") && has("Igniter"),
            } && (!has("Corrosive") || form.channel == Heavy)
                && (!has("Cold") || form.channel == Neutral),
            "properties that match the transport channel",
        )?;
        let settles = if let Some(name) = &form.settles {
            let film = cell(cells, &Name(name.clone()))?;
            film.require(
                !matches!(film.mat.phase, Phase::Gas | Phase::Energy),
                "a physical residue",
            )?;
            Some(MatId(film.mat.id))
        } else {
            None
        };
        field.forms[usize::from(id.0)] = Some(VaporForm {
            element: id,
            channel: form.channel,
            settles,
            cold: has("Cold"),
            corrosive: has("Corrosive"),
        });
        for name in &form.products {
            let gas = cell(cells, &Name(name.clone()))?;
            gas.require(
                gas.mat.phase == Phase::Gas
                    && gas.mat.id != MatId::AIR.0
                    && gas.family() == form.family,
                "a gas product in its own family",
            )?;
            gas.require(
                field.products[usize::from(gas.mat.id)]
                    .replace(id)
                    .is_none(),
                "a single vapor destination",
            )?;
        }
    }
    for id in std::iter::once(&MatId::AIR).chain(&element.materials) {
        if field.form(*id).is_none() {
            return Err(format!("missing vapor profile for Element {}", id.0));
        }
    }
    Ok(())
}

impl Field {
    fn apply(&self, cells: &Cells, field: &mut FieldReactions) -> Result<(), String> {
        use VaporChannel::*;
        if self.ignite_above >= sim::GAS_DENS_MAX
            || self.flame_above > self.ignite_above
            || !(1..=sim::GAS_DENS_MAX).contains(&self.corrode_at)
        {
            return Err("unreachable field threshold".into());
        }
        for id in &self.hot {
            let c = cell(cells, id)?;
            let bit = FieldReactions::bit(MatId(c.mat.id));
            c.require(
                c.has(Property::Hot) && field.hot & bit == 0,
                "a unique hot source",
            )?;
            field.hot |= bit;
        }
        for &(channel, verb, above) in &self.heating {
            if !matches!(
                (channel, verb),
                (Fuel | Buoyant, Verb::Ignite) | (Heavy, Verb::Heat)
            ) || above >= sim::GAS_DENS_MAX
                || field.heating[channel as usize]
                    .replace(HeatResponse { verb, above })
                    .is_some()
            {
                return Err(format!("conflicting or invalid {channel:?} heating rule"));
            }
        }
        if let Some(chill) = &self.condense {
            let gas = cell(cells, &chill.vapor)?;
            let drop = cell(
                cells,
                gas.form
                    .cooler
                    .as_ref()
                    .ok_or("condensing vapor has no cooler form")?,
            )?;
            let surface = cell(cells, &chill.surface)?;
            gas.require(
                field
                    .product(MatId(gas.mat.id))
                    .is_some_and(|v| v.channel == Steam)
                    && drop.mat.phase == Phase::Liquid
                    && surface.has(Property::Cold)
                    && (1..=sim::GAS_DENS_MAX).contains(&chill.amount),
                "a condensable plume, cold surface and reachable density",
            )?;
            field.condensation = Some(Condensation {
                surface: MatId(surface.mat.id),
                into: MatId(drop.mat.id),
                amount: chill.amount,
            });
        }
        // A corrosive heavy form must not claim both Heat and Corrode
        // for the same static surface. A burning flag is a separate event.
        if field.hot & field.corrodible != 0
            && field.heating[Heavy as usize].is_some()
            && field.forms.iter().flatten().any(|v| v.corrosive)
        {
            return Err("a surface claims both Heat and Corrode".into());
        }
        Ok(())
    }
}
