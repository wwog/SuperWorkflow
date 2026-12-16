import React from "react";
export const Context = React.createContext();
export const useApp = () => React.useContext(Context);
