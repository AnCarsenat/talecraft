---
data:
  start: cave_mouth
  rooms:
    cave_mouth:
      name: Cave mouth
      desc: A cold wind blows from the dark. Behind you, grey daylight.
      exits: { north: hall }
      items: [lamp, boulder]
    hall:
      name: The hall
      desc: A long, low hall. Water drips somewhere, and the echo comes back late.
      exits: { south: cave_mouth, east: alcove }
      dark: true
    alcove:
      name: Alcove
      desc: A dry niche cut into the rock. Someone sat here once, a long time ago.
      exits: { west: hall }
      items: [iron_key]
      dark: true
---
# The cave

The **cave mouth** opens north into **the hall**, which is pitch black. From the hall, a
narrow **alcove** lies to the east.
