import { TOPICS_PATH } from "../../app/pages";
import { beginInitialTopics } from "./startup";

// Hand the document's initial requests to the route exactly once.
export const takeInitialTopics =
  location.pathname === TOPICS_PATH && typeof AbortSignal.any === "function"
    ? beginInitialTopics()
    : null;
