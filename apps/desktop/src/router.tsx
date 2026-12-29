import { createBrowserRouter, Outlet, RouterProvider } from "react-router-dom";
import AppsPage from "./components/apps/AppsPage.tsx";
import AssistantChatsPage from "./components/assistant/AssistantChatsPage.tsx";
import AssistantSettingsPage from "./components/assistant/AssistantSettingsPage.tsx";
import BackgroundRemoverPage from "./components/background-remover/BackgroundRemoverPage.tsx";
import CohereTranscriptionPage from "./components/cohere-transcription/CohereTranscriptionPage.tsx";
import { PageLayout } from "./components/common/PageLayout.tsx";
import DashboardPage from "./components/dashboard/DashboardPage.tsx";
import DictionaryPage from "./components/dictionary/DictionaryPage.tsx";
import FocusPage from "./components/focus/FocusPage.tsx";
import FocusSettingsPage from "./components/focus/FocusSettingsPage.tsx";
import HomePage from "./components/home/HomePage.tsx";
import OnboardingPage from "./components/onboarding/OnboardingPage.tsx";
import ErrorBoundary from "./components/root/ErrorBoundary.tsx";
import { AppHeader } from "./components/root/Header.tsx";
import { HeaderPortalProvider } from "./components/root/HeaderPortalContext.tsx";
import Root from "./components/root/Root.tsx";
import { Guard } from "./components/routing/Guard.tsx";
import { Redirect } from "./components/routing/Redirectors.tsx";
import SettingsPage from "./components/settings/SettingsPage.tsx";
import StylingPage from "./components/styling/StylingPage.tsx";
import TranscriptionsPage from "./components/transcriptions/TranscriptionsPage.tsx";

const AppWrapper = () => {
  return (
    <PageLayout header={<AppHeader />}>
      <Outlet />
    </PageLayout>
  );
};

export const browserRouter = createBrowserRouter([
  {
    path: "/",
    element: <Root />,
    errorElement: <ErrorBoundary />,
    children: [
      {
        index: true,
        element: <Redirect to="/dashboard" />,
      },
      {
        element: (
          <Guard node="onboarding">
            <AppWrapper />
          </Guard>
        ),
        children: [
          {
            path: "onboarding",
            element: <OnboardingPage />,
          },
        ],
      },
      {
        element: (
          <Guard node="dashboard">
            <AppWrapper />
          </Guard>
        ),
        children: [
          {
            path: "dashboard",
            element: <DashboardPage />,
            children: [
              {
                index: true,
                element: <HomePage />,
              },
              {
                path: "settings",
                element: <SettingsPage />,
              },
              {
                path: "transcriptions",
                element: <TranscriptionsPage />,
              },
              {
                path: "dictionary",
                element: <DictionaryPage />,
              },
              {
                path: "styling",
                element: <StylingPage />,
              },
              {
                path: "timestamps",
                element: <CohereTranscriptionPage />,
              },
              {
                path: "chats",
                element: <Redirect to="/dashboard/assistant" />,
              },
              {
                path: "assistant",
                element: <AssistantChatsPage />,
              },
              {
                path: "assistant/settings",
                element: <AssistantSettingsPage />,
              },
              {
                path: "apps",
                element: <AppsPage />,
              },
              {
                path: "focus",
                element: <FocusPage />,
              },
              {
                path: "focus/settings",
                element: <FocusSettingsPage />,
              },
              {
                path: "background-remover",
                element: <BackgroundRemoverPage />,
              },
            ],
          },
        ],
      },
    ],
  },
]);

export default function Router() {
  return (
    <HeaderPortalProvider>
      <RouterProvider router={browserRouter} />
    </HeaderPortalProvider>
  );
}
