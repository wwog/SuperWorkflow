import React from "react";

export const CanvasContext = React.createContext({});
export const useCanvas = () => React.useContext(CanvasContext);
