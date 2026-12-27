// The Lava control changes only the material. Three Ball variants, one
// carried double jet, three short-range double jets. All seven cost 100 in total.
pub const FULL: [&str; 7] = [
    "ball element:Acid on_impact liquid:Lava",
    "ball element:Acid range_up on_impact liquid:Lava",
    "ball element:Lava on_impact liquid:Acid size_up",
    "ball on_impact liquid:Acid liquid:Lava",
    "liquid:Acid liquid:Lava",
    "liquid:Acid range_up liquid:Lava",
    "liquid:Lava liquid:Acid range_up",
];

// The comparison keeps every detonation and projectile. Only
// substances change, so the common direct blast is still available.
pub const BURST: [&str; 7] = [
    "ball element:Gunpowder on_impact ball explosive liquid:Acid",
    "ball element:Gunpowder on_impact ball explosive gas element:Electricity",
    "ball element:Acid on_impact liquid:Lava",
    "ball element:Gunpowder on_impact liquid:Lava",
    "line element:Acid explosive",
    "ball element:Gunpowder explosive",
    "ball element:Acid explosive",
];

pub fn lava_only(text: &str) -> String {
    text.replace("Acid", "Lava")
        .replace("Gunpowder", "Lava")
        .replace("Electricity", "Lava")
}
