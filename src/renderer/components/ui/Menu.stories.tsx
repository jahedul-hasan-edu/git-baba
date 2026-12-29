import { useRef, useState } from 'react';
import { expect, fn, within } from 'storybook/test';
import preview from '../../../../.storybook/preview';
import { Button } from './Button';
import { Menu, MenuAction, MenuActions, MenuHead, MenuItem, MenuSep, MenuTitle, OptionRow } from './Menu';
import { SearchField } from './SearchField';
import { useTopLayer } from './useTopLayer';
import { Icon } from './Icon';

const copyPath = fn().mockName('copyPath');

const meta = preview.meta({
  component: Menu,
  subcomponents: { MenuItem, MenuTitle, MenuHead, MenuSep, MenuActions, MenuAction, OptionRow },
  tags: ['ai-generated'],
  parameters: { docs: { story: { inline: false, height: '260px' } } },
  args: {
    label: 'File actions',
    align: 'left',
    children: (
      <>
        <MenuItem icon={<Icon name="plus" />} hint="Space">
          Stage file
        </MenuItem>
        <MenuItem icon={<Icon name="copy" />} onClick={copyPath}>
          Copy path
        </MenuItem>
        <MenuItem icon={<Icon name="external" />} disabled title="This repository has no GitHub remote">
          View on GitHub
        </MenuItem>
        <MenuSep />
        <MenuItem icon={<Icon name="undo" />} danger>
          Discard changes…
        </MenuItem>
      </>
    ),
  },
  render: function Render(args) {
    const [open, setOpen] = useState(false);
    const box = useRef<HTMLDivElement>(null);
    useTopLayer(open, () => setOpen(false), box);
    return (
      <div className="pop-anchor" ref={box}>
        <Button aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
          Actions
        </Button>
        {open && <Menu {...args} onClick={() => setOpen(false)} />}
      </div>
    );
  },
});

export const Default = meta.story({
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: 'Actions' }));
    await expect(await canvas.findByRole('menu', { name: 'File actions' })).toHaveFocus();
    await expect(canvas.getByRole('menuitem', { name: 'View on GitHub' })).toBeDisabled();
  },
});

/** The arrow keys skip what is not available, and closing gives the focus back. */
export const ByKeyboard = meta.story({
  play: async ({ canvas, userEvent }) => {
    copyPath.mockClear();
    const button = canvas.getByRole('button', { name: 'Actions' });
    await userEvent.click(button);
    await userEvent.keyboard('{ArrowUp}');
    await expect(canvas.getByRole('menuitem', { name: 'Discard changes…' })).toHaveFocus();
    await userEvent.keyboard('{ArrowUp}{Enter}');
    await expect(copyPath).toHaveBeenCalledOnce();
    await expect(canvas.queryByRole('menu')).toBeNull();
    await expect(button).toHaveFocus();
  },
});

export const Escape = meta.story({
  play: async ({ canvas, userEvent }) => {
    const button = canvas.getByRole('button', { name: 'Actions' });
    await userEvent.click(button);
    await userEvent.keyboard('{Escape}');
    await expect(canvas.queryByRole('menu')).toBeNull();
    await expect(button).toHaveFocus();
  },
});

/** One of the items is the current one. */
export const Choices = meta.story({
  args: {
    label: 'View',
    children: (
      <>
        <MenuTitle>View</MenuTitle>
        <MenuItem checked>Unified</MenuItem>
        <MenuItem checked={false}>Side by side</MenuItem>
      </>
    ),
  },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: 'Actions' }));
    await expect(canvas.getByRole('menuitemradio', { name: 'Unified' })).toBeChecked();
  },
});

/** A list of open things: pick one, or close one with its ×. The menu stays open and keeps the focus. */
export const OpenThings = meta.story({
  render: function Render(args) {
    const [open, setOpen] = useState(['harbor', 'lighthouse', 'notes']);
    return (
      <Menu {...args} label="Open repositories">
        {open.map((name) => (
          <MenuItem key={name} checked={name === open[0]} onRemove={() => setOpen(open.filter((n) => n !== name))} removeLabel={`Close ${name}`}>
            {name}
          </MenuItem>
        ))}
      </Menu>
    );
  },
  play: async ({ canvas, userEvent }) => {
    const menu = canvas.getByRole('menu', { name: 'Open repositories' });
    await userEvent.click(canvas.getByRole('menuitem', { name: 'Close lighthouse' }));
    await expect(canvas.getAllByRole('menuitemradio').map((row) => row.textContent)).toEqual(['harbor', 'notes']);
    await expect(menu).toHaveFocus();
    await userEvent.pointer({ keys: '[MouseMiddle]', target: canvas.getByRole('menuitemradio', { name: 'notes' }) });
    await expect(canvas.getAllByRole('menuitemradio')).toHaveLength(1);
  },
});

/** Under a list to pick from, such as the branches or the repositories. */
export const Actions = meta.story({
  render: () => (
    <MenuActions>
      <MenuAction icon="plus" onClick={copyPath}>
        Create
      </MenuAction>
      <MenuAction icon="merge">Merge</MenuAction>
      <MenuAction icon="box" disabled title="Nothing to stash">
        Stash
      </MenuAction>
    </MenuActions>
  ),
  play: async ({ canvas, userEvent }) => {
    copyPath.mockClear();
    await userEvent.click(canvas.getByRole('button', { name: 'Create' }));
    await expect(copyPath).toHaveBeenCalledOnce();
    await expect(canvas.getByRole('button', { name: 'Stash' })).toBeDisabled();
  },
});

export const TwoLines = meta.story({
  args: {
    label: 'How to open it',
    children: (
      <>
        <MenuItem checked note="Reviewers are asked now">
          Pull request
        </MenuItem>
        <MenuItem checked={false} note="Can’t be merged until it is ready">
          Draft
        </MenuItem>
      </>
    ),
  },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: 'Actions' }));
    await expect(canvas.getByRole('menuitemradio', { name: /^Draft/ })).toHaveTextContent('Can’t be merged until it is ready');
  },
});

/** Opened with a right-click: it stays inside the window. */
export const ContextMenu = meta.story({
  render: (args) => <Menu {...args} at={{ x: 9999, y: 40 }} />,
  args: {
    label: 'Actions for harbor',
    children: (
      <>
        <MenuHead name="harbor">octo-dev/harbor</MenuHead>
        <MenuItem icon={<Icon name="star" filled />}>Add to favorites</MenuItem>
        <MenuItem icon={<Icon name="folder" />}>Open in File Explorer</MenuItem>
      </>
    ),
  },
  play: async ({ canvas }) => {
    const box = canvas.getByRole('menu').getBoundingClientRect();
    await expect(box.right).toBeLessThanOrEqual(window.innerWidth);
  },
});

/** Opened from a bar at the bottom that would cut it off: it lies over the whole window, above its button. */
export const FromBar = meta.story({
  render: function Render(args) {
    const [open, setOpen] = useState(false);
    const button = useRef<HTMLButtonElement>(null);
    const box = useRef<HTMLDivElement>(null);
    useTopLayer(open, () => setOpen(false), [box, button]);
    return (
      <div className="shell">
        <div className="grow" />
        <footer className="app-footer">
          <span className="spacer" />
          <Button ref={button} size="sm" aria-haspopup="menu" aria-expanded={open} onClick={() => setOpen(!open)}>
            Actions
          </Button>
          {open && <Menu {...args} ref={box} from={button} align="right" onClick={() => setOpen(false)} />}
        </footer>
      </div>
    );
  },
  decorators: [
    (Story) => (
      <div className="sb-window">
        <Story />
      </div>
    ),
  ],
  parameters: { layout: 'fullscreen' },
  play: async ({ canvas, canvasElement, userEvent }) => {
    const button = canvas.getByRole('button', { name: 'Actions' });
    await userEvent.click(button);
    const menu = await within(canvasElement.ownerDocument.body).findByRole('menu', { name: 'File actions' });
    const at = button.getBoundingClientRect();
    await expect(menu.getBoundingClientRect().bottom).toBeLessThanOrEqual(at.top);
    await expect(Math.abs(menu.getBoundingClientRect().right - at.right)).toBeLessThan(2);
    // A second click on the button closes it.
    await userEvent.click(button);
    await expect(menu).not.toBeInTheDocument();
  },
});

/** The same box and rows for a list to search and pick from. */
export const Picker = meta.story({
  render: function Render() {
    const [query, setQuery] = useState('');
    const [picked, setPicked] = useState('main');
    return (
      <div className="pop-anchor">
        <div className="ui-menu ui-menu-left ui-pick">
          <SearchField value={query} onChange={setQuery} placeholder="Find a branch…" />
          <div className="ui-pick-list" role="listbox" aria-label="Branches">
            {['main', 'develop', 'feature/login-form'].filter((b) => b.includes(query)).map((b) => (
              <OptionRow key={b} selected={b === picked} onClick={() => setPicked(b)}>
                {b}
              </OptionRow>
            ))}
          </div>
        </div>
      </div>
    );
  },
  play: async ({ canvas, userEvent }) => {
    await userEvent.type(canvas.getByRole('searchbox', { name: 'Find a branch…' }), 'dev');
    await userEvent.click(canvas.getByRole('option', { name: 'develop' }));
    await expect(canvas.getByRole('option', { name: 'develop' })).toHaveAttribute('aria-selected', 'true');
    await expect(canvas.getAllByRole('option')).toHaveLength(1);
  },
});

/** When the row is too narrow for both, the hint is cut and the action stays readable. */
export const LongHint = meta.story({
  args: {
    label: 'Kind of change',
    children: (
      <MenuItem icon={<Icon name="refresh" />} hint="Code change that neither fixes a bug nor adds a feature">
        refactor
      </MenuItem>
    ),
  },
  play: async ({ canvas, userEvent }) => {
    await userEvent.click(canvas.getByRole('button', { name: 'Actions' }));
    const label = await canvas.findByText('refactor');
    await expect(label.scrollWidth).toBeLessThanOrEqual(label.clientWidth);
  },
});
