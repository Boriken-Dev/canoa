import { SurfacePanelTab } from './sdk/panel.js';
import { env } from './sdk/host.js';

export class FilesTab extends SurfacePanelTab {
  static tab = 'overlay_files';
  static title = 'Session files';

  surface({ folder }) {
    const files = env().path(folder).iterdir().map(file => file.name).sort();
    return [{
      version: '1.0',
      createSurface: {
        surfaceId: 'files',
        dataModel: { files },
        components: [
          { id: 'root', component: 'Column', children: ['fileNames', 'rename'] },
          { id: 'fileNames', component: 'Text', text: files.join('\n') },
          {
            id: 'rename',
            component: 'Button',
            child: 'renameLabel',
            action: { event: { name: 'rename', context: { folder, from: 'before.txt', to: 'after.txt' } } },
          },
          { id: 'renameLabel', component: 'Text', text: 'Rename file' },
        ],
      },
    }];
  }

  action({ name, surfaceId, context }) {
    if (name !== 'rename') return [];
    const { folder, from, to } = context;
    const root = env().path(folder);
    root.joinpath(from).rename(root.joinpath(to));
    return [{ version: '1.0', updateDataModel: { surfaceId, path: '/renamed', value: to } }];
  }
}
