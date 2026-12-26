/// What a terminal may answer by itself while it reads what a program prints.
library;

/// The answers an emulator gives a program that asks about it, whole: which terminal it is, where the cursor is, which modes are on, its
/// size, its colours, what a key sends. Each is digits and a fixed alphabet within its frame, with no control character in it, so none
/// can press a key at a prompt.
final _known = RegExp(
  '^(?:'
  // CSI: attributes, status, positions, modes, sizes.
  r'\x1b\[[?>=]?[0-9;:]{0,200}[ "$' "'" r'*]{0,2}[A-Za-z{|}~]'
  '|'
  // DCS: the unit's id, the version, a setting, a capability in hexadecimal, a checksum, the tab stops.
  r'\x1bP(?:!\|[0-9A-Fa-f]{0,16}|>\|[0-9A-Za-z .()_-]{0,64}|[01]\$r(?:[0-9;:]{0,200}[ "$' "'" r'*]{0,2}[A-Za-z{|}~]{0,2})|[01]\+r[0-9A-Fa-f=;]{0,4096}|[0-9]{0,6}!~[0-9A-F]{4}|2\$u[0-9/]{0,4096})\x1b\\'
  '|'
  // OSC: colours, the size of a cell.
  r'\x1b\](?:[0-9]{1,3};(?:[0-9]{1,3};)?rgba?:[0-9A-Fa-f/]{1,40}|1337;ReportCellSize=[0-9.;]{0,60})\x1b\\'
  r')$',
);

/// Whether [data], which the emulator would send while it reads a program's output, is an answer of a known form. Anything else is
/// dropped: what a program prints may come from a file or another computer, and an answer that carries its own text back would arrive at
/// the prompt as if it had been typed.
bool isPlainAnswer(String data) => _known.hasMatch(data);
