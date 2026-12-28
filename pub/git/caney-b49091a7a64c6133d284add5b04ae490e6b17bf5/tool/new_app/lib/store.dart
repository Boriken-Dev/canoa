import 'package:caney/shell.dart';
import 'package:path_provider/path_provider.dart';

/// Gives the place where the text of a name is kept from one run to the next.
typedef OpenStore = SyncLayoutStore Function(String name);

/// Files in the folder the system gives this app. In a browser it is `store_web.dart` instead.
Future<OpenStore> openStores() async {
  final folder = await getApplicationSupportDirectory();
  return (name) => fileLayoutStore('${folder.path}/$name.json');
}
