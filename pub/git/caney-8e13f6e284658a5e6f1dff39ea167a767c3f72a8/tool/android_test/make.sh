#!/bin/sh
# make.sh FOLDER: the app of MEASURED.md, made by `caney create` and given the files of app/. Run `flutter pub get` in
# this package first, then build in FOLDER:
#   flutter build apk --release --target-platform android-arm64
# DART is the dart of a Flutter that has Android's engine files (default: the one on the PATH).
set -eu
here=$(cd "$(dirname "$0")" && { pwd -W 2>/dev/null || pwd; })
caney=$(cd "$here/../.." && { pwd -W 2>/dev/null || pwd; })
folder=${1:?make.sh FOLDER}

"${DART:-dart}" "$caney/bin/caney.dart" create "$folder" \
  --name caneycheck --org dev.boriken --platforms android --caney "$caney"
cp "$here"/app/lib/*.dart "$folder/lib/"
# The new app's test is of the files just replaced.
echo 'void main() {}' >"$folder/test/app_test.dart"
cp "$here/app/android/MainActivity.kt" "$folder/android/app/src/main/kotlin/dev/boriken/caneycheck/"
# A link of its own: Flutter takes an address from another program only where the manifest declares it.
manifest="$folder/android/app/src/main/AndroidManifest.xml"
awk '{ print } /<\/intent-filter>/ && !done { done = 1
  print "            <intent-filter>"
  print "                <action android:name=\"android.intent.action.VIEW\"/>"
  print "                <category android:name=\"android.intent.category.DEFAULT\"/>"
  print "                <category android:name=\"android.intent.category.BROWSABLE\"/>"
  print "                <data android:scheme=\"caneycheck\"/>"
  print "            </intent-filter>" }' "$manifest" >"$manifest.new"
mv "$manifest.new" "$manifest"
# Nothing of Gradle's or Kotlin's stays running after a build, and Gradle's memory is bounded.
cat >>"$folder/android/gradle.properties" <<'END'
org.gradle.daemon=false
kotlin.compiler.execution.strategy=in-process
org.gradle.jvmargs=-Xmx3g
END
