import 'app_player.dart';
import 'values.dart';

/// What `standIn` set, until it is taken away. Null: the platform answers.
AppPlayer Function()? standInPlayer;
Plays Function(Packaging, String?)? standInPlays;
PackagingUse Function(Packaging)? standInUse;
