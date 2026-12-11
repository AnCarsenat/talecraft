---
data:
  start: courtyard
  rooms:
    courtyard:
      name: Courtyard
      desc: Wind tugs at your coat. The tower door stands open to the north; an old well sits to the east.
      exits: { north: stairs, east: well }
    well:
      name: The well
      desc: A mossy well with a winch. A rope runs down into the dark.
      exits: { west: courtyard }
    stairs:
      name: Spiral stairs
      desc: Stone steps wind upwards to an iron door.
      exits: { south: courtyard, up: top }
    top:
      name: The lamp room
      desc: A great lamp, cold, waits under the glass dome.
      exits: { down: stairs }
  flags: { door_open: false, bucket_up: false, won: false }
---
# The tower

A **courtyard** with a **well** to the east, and the **spiral stairs** to the north
leading up to the **lamp room**, behind a locked iron door.
