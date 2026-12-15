/// A small pill with a number in it, read out as words ("3 posts") rather
/// than as a bare "3" that a screen reader would leave unexplained.
export function CountBadge({ count, label }: { count: number; label: string }) {
  return (
    <span className="count-badge">
      <span aria-hidden="true">{count}</span>
      <span className="sr-only">{label}</span>
    </span>
  );
}
