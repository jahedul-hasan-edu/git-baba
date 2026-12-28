import { useRef } from 'react';
import { createPortal } from 'react-dom';
import { Icon } from '../../components/ui/Icon';
import { Menu, MenuItem, MenuSep } from '../../components/ui/Menu';
import { useTopLayer } from '../../components/ui/useTopLayer';
import { REPLACE_KEYS, shortcut } from '../../services/keys';

/** What can be done with the text right now. One that is missing is shown greyed out. */
export interface EditActions {
  undo?: () => void;
  redo?: () => void;
  cut?: () => void;
  copy?: () => void;
  paste?: () => void;
  selectAll: () => void;
  find: () => void;
  replace?: () => void;
}

/** The right-click menu of an opened file. A file that can't be changed only offers Copy, Select all and Find. */
export function EditMenu({ at, readOnly = false, actions, onClose }: { at: { x: number; y: number }; readOnly?: boolean; actions: EditActions; onClose: () => void }) {
  const box = useRef<HTMLDivElement>(null);
  useTopLayer(true, onClose, box);
  const item = (label: string, icon: 'undo' | 'redo' | 'cut' | 'copy' | 'paste', key: string, run?: () => void) => (
    <MenuItem icon={<Icon name={icon} />} hint={shortcut('Ctrl', key)} disabled={!run} onClick={run}>
      {label}
    </MenuItem>
  );
  return createPortal(
    <Menu ref={box} at={at} label="Edit" onClick={onClose}>
      {!readOnly && (
        <>
          {item('Undo', 'undo', 'Z', actions.undo)}
          {item('Redo', 'redo', 'Y', actions.redo)}
          <MenuSep />
          {item('Cut', 'cut', 'X', actions.cut)}
        </>
      )}
      {item('Copy', 'copy', 'C', actions.copy)}
      {!readOnly && item('Paste', 'paste', 'V', actions.paste)}
      <MenuSep />
      <MenuItem icon={<Icon name="list" />} hint={shortcut('Ctrl', 'A')} onClick={actions.selectAll}>
        Select all
      </MenuItem>
      <MenuSep />
      <MenuItem icon={<Icon name="search" />} hint={shortcut('Ctrl', 'F')} onClick={actions.find}>
        Find
      </MenuItem>
      {!readOnly && (
        <MenuItem icon={<Icon name="swap" />} hint={shortcut(...REPLACE_KEYS)} onClick={actions.replace}>
          Replace
        </MenuItem>
      )}
    </Menu>,
    document.body,
  );
}
