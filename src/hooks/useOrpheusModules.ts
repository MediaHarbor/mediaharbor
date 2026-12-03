import { useQuery } from '@tanstack/react-query';
import { tauriAPI } from '@/tauri-bridge';

export const orpheusKeys = {
  status: ['orpheus', 'status'] as const,
};

const NONE: ReadonlySet<string> = new Set();

export function useInstalledOrpheusModules(): ReadonlySet<string> {
  const { data } = useQuery({
    queryKey: orpheusKeys.status,
    queryFn: () => tauriAPI.orpheus.checkDeps(),
    staleTime: 0,
  });
  if (!data?.orpheus_installed) return NONE;
  return new Set(data.modules.filter((m) => m.installed).map((m) => m.id));
}
