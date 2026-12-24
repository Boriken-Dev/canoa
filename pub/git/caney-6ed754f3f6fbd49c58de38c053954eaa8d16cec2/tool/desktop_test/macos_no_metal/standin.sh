#!/bin/sh
# Prints the path of the Metal stand-in (NoMetal.m) built in the folder given, when this Mac has no Metal device; prints nothing
# when it has one. Exit code 2 when either does not compile. check_macos.sh and restart_macos.sh start the test app with
# DYLD_INSERT_LIBRARIES set to what it prints, and nothing else:
#
#   insert=$(sh tool/desktop_test/macos_no_metal/standin.sh "$work") || exit 2
set -u
here=$(cd "$(dirname "$0")" && pwd)
work=$1
printf '%s\n' '#import <Metal/Metal.h>' 'int main(void) { return MTLCreateSystemDefaultDevice() != nil ? 0 : 1; }' > "$work/metal.m"
if ! xcrun clang -fobjc-arc -framework Metal -o "$work/metal" "$work/metal.m" >&2; then
  echo "the Metal probe did not compile" >&2
  exit 2
fi
if "$work/metal"; then exit 0; fi
if ! xcrun clang -dynamiclib -fno-objc-arc -framework Foundation -framework Metal -framework IOSurface \
  -o "$work/libNoMetal.dylib" "$here/NoMetal.m" >&2; then
  echo "the Metal stand-in did not compile" >&2
  exit 2
fi
echo "$work/libNoMetal.dylib"
