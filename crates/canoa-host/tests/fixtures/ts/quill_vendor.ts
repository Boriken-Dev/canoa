// The vendor example, written in TypeScript: interfaces, annotations, generics and a type-only import, all erased before it runs.
import { AgentVendor } from '../sdk/vendor.js';
import type { Standard } from './types.js';

interface Mode<Id extends string = string> {
  id: Id;
  title: string;
}

const MARK: string =
  "<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 24 24'>" +
  "<path d='M3 3h18L3 21h18' fill='none' stroke='#2563EB' stroke-width='2'/></svg>";

function modes<T extends Mode>(...each: T[]): T[] {
  return each.map((one: T): T => ({ ...one }));
}

export class Quill extends AgentVendor {
  static agent: string = 'quill';
  static title = 'Quill';
  static program = 'Quill Agent';
  static vendor = 'quill-labs';
  static aos = 'quill';
  static model_variable = 'QUILL_MODEL';
  static standards: Standard[] = [{ id: 'quill-key', title: 'Quill API key' }];
  static names = ['quill-agent'];
  static modes = modes<Mode<'ask' | 'code'>>(
    { id: 'ask', title: 'Ask' },
    { id: 'code', title: 'Code' },
  );
  static mark = MARK as string;
}
