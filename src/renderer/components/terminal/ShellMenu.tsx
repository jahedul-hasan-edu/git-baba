import { useRef, type RefObject } from 'react';
import { openAsAdmin, openShell, useTerminals } from '../../services/terminals';
import { Icon } from '../ui/Icon';
import { Menu, MenuItem, MenuSep } from '../ui/Menu';
import { useTopLayer } from '../ui/useTopLayer';
import { shellIcon } from './shellIcon';

interface Props {
  repoId: string;
  /** The button that opens it. */
  from: RefObject<HTMLButtonElement | null>;
  align?: 'left' | 'right';
  onClose: () => void;
}

/** The shells of this computer. Each item is a button that opens a new terminal, so none is marked as the current one. */
export function ShellMenu({ repoId, from, align, onClose }: Props) {
  const { shells } = useTerminals();
  const box = useRef<HTMLDivElement>(null);
  useTopLayer(true, onClose, [box, from]);
  if (!shells.length) return null;

  const admin = shells.filter((x) => x.admin);
  return (
    <Menu ref={box} from={from} align={align} label="Shell" onClick={onClose}>
      <MenuItem icon={<Icon name="terminal" />} hint={shells[0].name} onClick={() => openShell(repoId, 'default')}>
        Default
      </MenuItem>
      {shells.map((x) => (
        <MenuItem key={x.id} icon={<Icon name={shellIcon(x.name)} />} onClick={() => openShell(repoId, x.id)}>
          {x.name}
        </MenuItem>
      ))}
      {admin.length > 0 && <MenuSep />}
      {admin.map((x) => (
        <MenuItem key={x.id} icon={<Icon name={shellIcon(x.name)} />} hint={<Icon name="shield" size={14} />} onClick={() => openAsAdmin(repoId, x.id)}>
          {x.name} (Admin)
        </MenuItem>
      ))}
    </Menu>
  );
}
