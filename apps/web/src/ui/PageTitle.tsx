import { useEffect, useRef } from "react";

interface PageTitleProps {
  readonly children: string;
  readonly documentTitle: string;
  readonly className?: string;
}

export function PageTitle({ children, documentTitle, className }: PageTitleProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    document.title = documentTitle;
    heading.current?.focus({ preventScroll: true });
  }, [documentTitle]);
  return (
    <h1 ref={heading} tabIndex={-1} className={className}>
      {children}
    </h1>
  );
}
