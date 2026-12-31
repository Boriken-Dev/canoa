# A DASH manifest for a channel just tuned

What a server does so that `caney_player` shows a channel's first fragment still and begins once enough is in hand,
instead of holding the manifest back until there is more. What the player does: `AGENTS.md`, "A live item's start".
The behaviour of dash.js below is that of 5.3.0.

## The manifest

- `availabilityStartTime`: the wall clock at which the media's time 0 was filmed, neither earlier nor less the delay, and the
  same on every later read. Moved later by 1 s or more, the item stands or jumps back.
- `Period@start`: `PT0S`.
- `presentationTimeOffset`: where the media's own times do not begin at 0.
- `timeShiftBufferDepth`, where given: no less than the delay.
- `UTCTiming`: a `Date` header has whole seconds only.

## The segments

- **All of one length from the first:** `SegmentTemplate@duration` serves, and the player knows of each without reading the
  manifest again.
- **A first segment shorter than the rest:** a `SegmentTimeline` that lists each, the one being made included where they come
  in chunks. With chunks `@duration` stands then, and `r="-1"` stands after the second segment.
- With a `SegmentTimeline` dash.js reads the manifest once a second at most, and half-second segments want a delay of 2 s not
  to stand now and then.
- In chunks, `availabilityTimeOffset` is a segment's length less a chunk's, and `availabilityTimeComplete` is `false`: the
  player reads a chunk's length there, to know how much it must have before it begins.
- Without `availabilityTimeOffset` a segment is asked for only once it is whole, so the picture waits for the first.

## When it answers

Once the first fragment of the picture and of the sound is made.

## Other players

A player that does not wait stands on such a manifest, or with chunks plays it at half speed. How the two are told apart is
for the app and its server to agree, as by a word in the address. The manifest is read again with that word; a `Location` or
a redirect has to keep it.
