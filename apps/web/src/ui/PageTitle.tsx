import { useEffect, useRef } from "react";

interface PageTitleProps {
  readonly children: string;
  readonly documentTitle: string;
  readonly className?: string;
  readonly id?: string;
  readonly title?: string;
}

export function PageTitle({ children, documentTitle, className, id, title }: PageTitleProps) {
  const heading = useRef<HTMLHeadingElement>(null);
  useEffect(() => {
    document.title = documentTitle;
    heading.current?.focus({ preventScroll: true });
  }, [documentTitle]);
  return (
    <h1 ref={heading} id={id} title={title} tabIndex={-1} className={className}>
      {children}
    </h1>
  );
}
