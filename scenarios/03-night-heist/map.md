---
data:
  start: docks
  rooms:
    docks:
      name: The docks
      desc: Black water slaps the pilings. A rowing boat waits, and Vex in it.
      exits: { north: alley }
    alley:
      name: Fishmongers' alley
      desc: It stinks of yesterday's catch. The townhouse wall rises to the north.
      exits: { south: docks, north: garden }
    garden:
      name: The Duke's garden
      desc: Clipped hedges, a dry fountain. A lit window to the west; the hall door to the north.
      exits: { south: alley, west: study, north: hall }
    study:
      name: The study
      desc: Leather, ink, a desk with a ledger left open.
      exits: { east: garden }
      items: [ledger]
    hall:
      name: The great hall
      desc: Portraits watch from the walls. At the far end, a steel vault door with a brass keypad.
      exits: { south: garden, north: vault }
    vault:
      name: The vault
      desc: Velvet, cold air, and a crown on a cushion.
      exits: { south: hall }
      items: [crown]
  flags: { vault_open: false, alarm: false, won: false, code: "741" }
---
# The townhouse

The **docks** lead north up **Fishmongers' alley** to the **Duke's garden**. From the
garden: the **study** (west) and the **great hall** (north), where the **vault** door is.
