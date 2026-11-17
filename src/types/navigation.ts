export type MainViewTab = 'all' | 'movies' | 'tvshows' | 'youtube' | 'music' | string;

export interface AppNavigationState {
  currentView: MainViewTab;
  activeNavId: string;
}
