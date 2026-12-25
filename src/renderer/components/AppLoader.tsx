import { useRef } from 'react';
import { useLoader } from '../services/loader';
import { Baba } from './ui/Baba';
import { Button } from './ui/Button';
import { Seconds } from './ui/Loading';
import { useTopLayer } from './ui/useTopLayer';

/**
 * Baba over the lightly blurred app, for the work that `useTask` reports: a repository that opens, or the action
 * of a dialog, which steps aside meanwhile. App renders it once.
 */
export function AppLoader() {
  const { phase, task } = useLoader();
  const box = useRef<HTMLDivElement>(null);
  const stop = phase === 'busy' ? task.stop : undefined;
  useTopLayer(!!stop, () => stop?.run(), box, { modal: true });
  if (phase === 'hidden') return null;
  const done = phase !== 'busy' && !!task.done;
  return (
    <div ref={box} className={`app-loader ${phase} ${task.dialog ? 'over' : ''}`}>
      <Baba mood={done ? 'done' : 'busy'} progress={task.progress} />
      <div className="app-loader-text">
        <span role="status" aria-label={task.text ? undefined : 'Working'}>
          {done ? task.done : task.text}
        </span>
        {phase === 'busy' && <Seconds key={task.text} />}
      </div>
      {stop && <Button onClick={stop.run}>{stop.label}</Button>}
    </div>
  );
}
