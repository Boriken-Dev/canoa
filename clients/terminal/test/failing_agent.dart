import 'dart:io';

void main(List<String> args) {
  if (args.isEmpty) stderr.writeln('first\n\x1b[31mout of room\x1b[0m');
  exit(17);
}
