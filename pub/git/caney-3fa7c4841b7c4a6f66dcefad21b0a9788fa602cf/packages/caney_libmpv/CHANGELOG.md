# Changelog

## Unreleased

- libmpv for a Windows app with `media_kit`, x86-64 and Arm64: a build hook takes it from a folder the app names, else
  from the computer's cache, else builds it from pinned sources with nothing installed. On x86-64 it brings ANGLE, so
  `media_kit_video` draws; on Arm64 there is no ANGLE, and no picture.
